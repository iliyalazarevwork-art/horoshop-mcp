// Starts the extension as Claude Desktop does: the official library unpacks the file and makes
// the command for this system from the manifest and from the fields that a person fills in.
//
//   npm install --no-save @anthropic-ai/mcpb@2.1.2
//   node packaging/claude-desktop/check.mjs files/horoshop-mcp.mcpb
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { getMcpConfigForManifest, unpackExtension } from "@anthropic-ai/mcpb";

const extensionPath = mkdtempSync(join(tmpdir(), "horoshop-mcp-"));
if (!(await unpackExtension({ mcpbPath: process.argv[2], outputDir: extensionPath, silent: true }))) {
  throw new Error("the file does not unpack");
}
const manifest = JSON.parse(readFileSync(join(extensionPath, "manifest.json"), "utf8"));
const userConfig = { address: "shop.example.com", login: "login", password: "password" };
const { command, args, env } = await getMcpConfigForManifest({ manifest, extensionPath, systemDirs: {}, userConfig, pathSeparator: sep });
console.log(command);

const server = spawn(command, args, { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "inherit"] });
const params = { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "check", version: "1" } };
server.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params }) + "\n");
let answer = "";
for await (const part of server.stdout) answer += part;
const { serverInfo } = JSON.parse(answer).result;
if (serverInfo.version !== manifest.version) {
  throw new Error(`the program is ${serverInfo.version}, but the extension is ${manifest.version}`);
}
console.log(`✅ ${serverInfo.name} ${serverInfo.version} answers`);
