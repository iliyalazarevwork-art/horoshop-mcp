# How to install

[Українською](install.uk.md)

Before you start, make a separate administrator for the server in the admin panel of the store. The server needs its login and password.

- [Claude Desktop](#claude-desktop): one file, no terminal
- [Install the program](#install-the-program): one command for all other AI programs
- [Programs with a command](#programs-with-a-command): Claude Code, Codex, Gemini CLI, Qwen Code, OpenCode, Cline CLI, GitHub Copilot CLI
- [Programs with a JSON file](#programs-with-a-json-file): Cursor, VS Code, Windsurf, Kiro, Warp, LM Studio, Cline, JetBrains and others
- [Programs with their own format](#programs-with-their-own-format): Zed, Kilo Code, Goose, Hermes, Amp, Crush
- [Agents with their own rights](#agents-with-their-own-rights)
- [If something does not work](#if-something-does-not-work)
- [Update and remove](#update-and-remove)

## Claude Desktop

1. Download [horoshop-mcp.mcpb](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/horoshop-mcp.mcpb). It is one file for macOS and Windows.
2. Open it with a double click. Or in Claude open Settings, Desktop app, Manage next to Extensions, and drag the file onto the page.
3. Press Install. Enter the address of the store, the login and the password.

To change them later, open the same page and click the extension.

Claude keeps the password in the protected storage of the system: Keychain on macOS, Credential Manager on Windows.

Two fields say what Claude may do. «Тільки читати» refuses every change of the store. «Точні права» is for a rule, for example `full,orders:read`: Claude does everything, but it does not change an order. [All levels, sections and tools](../README.md#what-the-ai-may-do).

One extension works with one store. For several stores [install the program](#install-the-program) and use the [JSON file](#programs-with-a-json-file).

## Install the program

macOS and Linux:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

It puts one file into `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\horoshop-mcp`) and changes nothing else. Read the script first if you want: [install.sh](../packaging/install.sh), [install.ps1](../packaging/install.ps1).

Then two commands:

```bash
horoshop-mcp login      # opens a page on your computer: the store, the login, the password, what the AI may do
horoshop-mcp connect    # prints the settings for your AI program, with the full path
```

Other ways: take the archive for your system from [the latest release](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest), or build the program with [Rust](https://rustup.rs/), about three minutes:

```bash
cargo install --locked --git https://github.com/iliyalazarevwork-art/horoshop-mcp
```

## Full path and short list of tools

The examples below have two things in common.

- **`/full/path/horoshop-mcp`**: put your path here, `horoshop-mcp connect` prints it. A program with windows does not see the folders of the terminal, so the short name often does not work. In JSON on Windows every `\` is `\\`.
- **`--tools compact`**: the model sees 3 tools that reach every operation. Without it the model gets the full list, more than 130 tools, at the start of each chat. Claude loads tools on demand, so it does not need this option. Other programs work faster and cheaper with it.

## Programs with a command

Run one line in a terminal:

```bash
claude mcp add --scope user horoshop -- /full/path/horoshop-mcp
codex mcp add horoshop -- /full/path/horoshop-mcp --tools compact
gemini mcp add --scope user horoshop /full/path/horoshop-mcp -- --tools compact
qwen mcp add --scope user horoshop /full/path/horoshop-mcp -- --tools compact
opencode mcp add horoshop -- /full/path/horoshop-mcp --tools compact
cline mcp add horoshop --yes -- /full/path/horoshop-mcp --tools compact
copilot mcp add horoshop -- /full/path/horoshop-mcp --tools compact
```

They are, in the same order: [Claude Code](https://code.claude.com/docs/en/mcp), [Codex](https://developers.openai.com/codex/mcp), [Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md), [Qwen Code](https://github.com/QwenLM/qwen-code/blob/main/docs/users/features/mcp.md), [OpenCode](https://opencode.ai/docs/mcp-servers), [Cline CLI](https://docs.cline.bot/mcp/mcp-overview), [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers).

OpenCode 2 adds the server only to the current project. Put `--global` before `--` for all projects.

## Programs with a JSON file

Put this into the file of your program. If the file already has `mcpServers`, add only the line with `horoshop`.

```json
{
  "mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

| Program | Where |
|---|---|
| [Cursor](https://cursor.com/docs/context/mcp) | `~/.cursor/mcp.json`, for one project `.cursor/mcp.json` |
| [VS Code with Copilot](https://code.visualstudio.com/docs/copilot/customization/mcp-servers) | `~/.copilot/mcp-config.json`. Add `"type": "stdio"` and `"tools": ["*"]` to the line. Or run «MCP: Add Server» and choose Copilot Global |
| [Windsurf, now Devin Desktop](https://docs.devin.ai/desktop/cascade/mcp) | `~/.config/devin/mcp_config.json`, on Windows `%APPDATA%\devin\mcp_config.json` |
| [Kiro](https://kiro.dev/docs/mcp/configuration/) | `~/.kiro/settings/mcp.json`, for one project `.kiro/settings/mcp.json` |
| [Warp](https://docs.warp.dev/agent-platform/capabilities/mcp/) | Settings, Agents, MCP servers, Add. Or `~/.warp/.mcp.json` |
| [Cline](https://docs.cline.bot/mcp/mcp-overview) | MCP Servers, Configure, Configure MCP Servers |
| [LM Studio](https://lmstudio.ai/docs/app/mcp) | Program, Install, Edit mcp.json |
| [JetBrains AI Assistant](https://www.jetbrains.com/help/ai-assistant/mcp.html) | Settings, Tools, AI Assistant, Model Context Protocol (MCP), Add |
| [Continue](https://docs.continue.dev/customize/deep-dives/mcp) | A new file `.continue/mcpServers/horoshop.json` in the project |
| [AnythingLLM](https://docs.anythingllm.com/mcp-compatibility/desktop) | `plugins/anythingllm_mcp_servers.json` in its storage folder, then Refresh on the page Agent Skills |
| [Jan](https://docs.jan.ai/desktop/mcp) | Settings, MCP Servers, +. There are fields instead of JSON: the path goes to Command, `--tools compact` to Arguments |
| [Claude Desktop](https://modelcontextprotocol.io/docs/develop/connect-local-servers) by hand, for several stores | Settings, Developer, Edit Config. Leave out `args`. Quit Claude and start it again |

## Programs with their own format

[Zed](https://zed.dev/docs/ai/mcp), in `settings.json`:

```json
{
  "context_servers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"], "env": {} }
  }
}
```

[Kilo Code](https://kilo.ai/docs/automate/mcp/using-in-kilo-code), in `~/.config/kilo/kilo.jsonc`:

```json
{
  "mcp": {
    "horoshop": { "type": "local", "command": ["/full/path/horoshop-mcp", "--tools", "compact"], "enabled": true }
  }
}
```

[Amp](https://github.com/sourcegraph/amp-examples-and-guides/blob/main/guides/mcp/amp-mcp-setup-guide.md), in `~/.config/amp/settings.json` (Windows: `%APPDATA%\amp\settings.json`):

```json
{
  "amp.mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

[Goose](https://goose-docs.ai/docs/getting-started/using-extensions), in `~/.config/goose/config.yaml`:

```yaml
extensions:
  horoshop:
    name: horoshop
    type: stdio
    cmd: /full/path/horoshop-mcp
    args: [--tools, compact]
    enabled: true
    timeout: 300
```

[Hermes Agent](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp), in `~/.hermes/config.yaml`:

```yaml
mcp_servers:
  horoshop:
    command: /full/path/horoshop-mcp
    args: [--tools, compact]
```

[Crush](https://crush.charm.land/integrations/mcps), in `~/.config/crush/crushrc`:

```bash
mcp add horoshop --command /full/path/horoshop-mcp --env HOROSHOP_TOOLS compact
```

[Codex](https://developers.openai.com/codex/mcp) without its command, in `~/.codex/config.toml`:

```toml
[mcp_servers.horoshop]
command = "/full/path/horoshop-mcp"
args = ["--tools", "compact"]
```

Your program is not here? Every program with MCP over stdio works. It needs only the command, the full path to `horoshop-mcp`.

## Agents with their own rights

One program can serve several agents. Each agent gets its own name, its own rights and its own line in the settings.

```bash
horoshop-mcp agent support full,orders:read   # this agent does not change an order
horoshop-mcp connect --agent support          # the settings for it, ready to copy
```

The line differs from the usual one in two things: the name of the server and `--agent support`.

```bash
claude mcp add --scope user horoshop-support -- /full/path/horoshop-mcp --agent support
```

- `horoshop-mcp agents` opens a page with the rights of every agent, tool by tool.
- `horoshop-mcp doctor --agent support` checks what this agent sees.
- Do not leave the usual line `horoshop` in the same program: the AI would use it without the limits.
- An agent that nobody made does not start.

[How to write a rule](../README.md#what-the-ai-may-do).

## If something does not work

`horoshop-mcp doctor` checks the settings and the access to every store.

| What you see | What to do |
|---|---|
| The program does not find `horoshop-mcp` | Give the full path: `horoshop-mcp connect` |
| `command not found` in a terminal after the installation | `~/.local/bin` is not in your `PATH`. Use the full path or add the folder |
| macOS says that it cannot check the developer | This happens to an archive that you downloaded with a browser. Run `xattr -d com.apple.quarantine /full/path/horoshop-mcp` |
| Windows SmartScreen stops the program | The same reason. Use the command for PowerShell, or press «More info», «Run anyway» |
| «Api module is not available» | Ask the support of Horoshop to turn the public API on. The operations of the admin panel work without it |
| The API does not accept the login, but the panel does | The API needs the «Логін» of the administrator, not the e-mail |
| The program says that there are too many tools | Add `--tools compact` |
| The AI says `denied` | A rule does not allow it. The answer names the rule. `horoshop-mcp agents` shows and changes the rules. In Claude Desktop open the page of the extension |

## Update and remove

To update, run the command of the installation again. For Claude Desktop open the new `.mcpb` file.

To remove, delete the program and two folders: `~/.config/horoshop-mcp` with the stores and the agents, and `~/.cache/horoshop-mcp` with the sessions. On Windows: `%APPDATA%\horoshop-mcp` and `%LOCALAPPDATA%\horoshop-mcp`.
