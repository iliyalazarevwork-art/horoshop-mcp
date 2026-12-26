//! `horoshop-mcp connect`: the lines that a person puts into an AI program. They have
//! the full path of this program, because a program with windows does not see the
//! folders of the terminal.

use serde_json::json;

const GUIDE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/install.md");

/// The end of the options of an AI program. When npm installed it, PowerShell takes a bare
/// «--» for itself, and the options of our server get lost or go to the AI program.
const END: &str = if cfg!(windows) { "\"--\"" } else { "--" };

/// The full path of this program.
pub fn program() -> String {
    let path = std::env::current_exe().and_then(std::path::absolute);
    path.map(|p| p.display().to_string()).unwrap_or_else(|_| "horoshop-mcp".into())
}

/// The program as a person writes it in a terminal, with the agent.
pub fn line(program: &str, agent: Option<&str>) -> String {
    let path = if program.contains(' ') { format!("\"{program}\"") } else { program.to_string() };
    agent.map_or(path.clone(), |a| format!("{path} --agent {a}"))
}

pub fn text(program: &str, agent: Option<&str>) -> String {
    let mut args = vec!["--tools", "compact"];
    args.extend(agent.iter().flat_map(|a| ["--agent", *a]));
    let name = agent.map_or("horoshop".to_string(), |a| format!("horoshop-{a}"));
    let json = json!({ "mcpServers": { &name: { "command": program, "args": args } } });
    let (path, line) = (line(program, None), line(program, agent));
    let more = agent.map(|a| format!(" --agent {a}")).unwrap_or_default();
    let rules = match agent {
        Some(a) => format!("What the agent may do: {path} agent {a}"),
        None => format!("Each AI can be an agent with its own rights: {path} agents"),
    };
    format!(
        "\
One command adds the server:

  Claude Code  claude mcp add --scope user {name} {END} {line}
  Codex        codex mcp add {name} {END} {line} --tools compact
  Gemini CLI   gemini mcp add --scope user {name} {path} {END} --tools compact{more}

Cursor, Windsurf and most other programs: put this into the JSON file with their settings

{json:#}

With \"--tools compact\" the model sees 3 tools that reach every operation, not the whole list.
Claude does not need it: it loads the tools on demand.

{rules}

Where the file of each program is: {GUIDE}
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The JSON block of the text, as a person copies it.
    fn block(text: &str) -> Value {
        let (from, to) = (text.find("\n{\n").unwrap(), text.rfind("\n}\n").unwrap());
        serde_json::from_str(&text[from..to + 2]).unwrap()
    }

    #[test]
    fn the_printed_settings_start_the_program_from_its_full_path() {
        let path = r"C:\Users\Ілля Л\horoshop-mcp.exe";
        let t = text(path, None);
        let one = &block(&t)["mcpServers"]["horoshop"];
        assert_eq!((&one["command"], &one["args"]), (&json!(path), &json!(["--tools", "compact"])));
        assert!(t.contains(&format!("horoshop {END} \"{path}\"")), "a path with a space needs quotes in a terminal: {t}");
        assert!(text("/bin/horoshop-mcp", None).contains(&format!("horoshop {END} /bin/horoshop-mcp\n")));
    }

    #[test]
    fn each_agent_gets_its_own_server_with_its_name() {
        let t = text("/bin/horoshop-mcp", Some("support"));
        assert_eq!(block(&t)["mcpServers"]["horoshop-support"]["args"], json!(["--tools", "compact", "--agent", "support"]));
        assert_eq!(t.matches("--agent support").count(), 3, "every command has the agent: {t}");
    }

    #[test]
    fn the_path_of_the_program_is_full() {
        assert!(std::path::Path::new(&program()).is_absolute());
    }
}
