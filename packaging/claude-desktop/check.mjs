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

/** The first answer of the program with the fields that a person filled in. */
async function start(fields) {
  const userConfig = { address: "shop.example.com", login: "login", password: "password", ...fields };
  const { command, args, env } = await getMcpConfigForManifest({ manifest, extensionPath, systemDirs: {}, userConfig, pathSeparator: sep });
  const server = spawn(command, args, { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "inherit"] });
  const params = { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "check", version: "1" } };
  server.stdin.end(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params }) + "\n");
  let answer = "";
  for await (const part of server.stdout) answer += part;
  return JSON.parse(answer).result;
}

const { serverInfo, instructions } = await start({});
if (serverInfo.version !== manifest.version) {
  throw new Error(`the program is ${serverInfo.version}, but the extension is ${manifest.version}`);
}
console.log(`✅ ${serverInfo.name} ${serverInfo.version} answers`);

// What a person chose must reach the program, and an empty field must not limit it.
const says = async (fields, text) => {
  if (!(await start(fields)).instructions.includes(text)) throw new Error(`${JSON.stringify(fields)} does not give «${text}»`);
};
if (!instructions.includes("repeat the call with dryRun:false")) throw new Error("the empty fields closed the store");
await says({ read_only: true }, "read-only");
await says({ access: "full,orders:read,admin_banner_create:off" }, "full,orders:read,admin_banner_create:off");
await says({ access: "write,orders:off", read_only: true }, "read,orders:off");
console.log("✅ the access of the person reaches the program");
