//! `horoshop-mcp connect`: the lines that a person puts into an AI program. They have
//! the full path of this program, because a program with windows does not see the
//! folders of the terminal.

use serde_json::json;

const GUIDE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/install.md");

/// The full path of this program.
pub fn program() -> String {
    let path = std::env::current_exe().and_then(std::path::absolute);
    path.map(|p| p.display().to_string()).unwrap_or_else(|_| "horoshop-mcp".into())
}

pub fn text(program: &str) -> String {
    let json = json!({ "mcpServers": { "horoshop": { "command": program, "args": ["--tools", "compact"] } } });
    let line = if program.contains(' ') { format!("\"{program}\"") } else { program.to_string() };
    format!(
        "\
One command adds the server:

  Claude Code  claude mcp add --scope user horoshop -- {line}
  Codex        codex mcp add horoshop -- {line} --tools compact
  Gemini CLI   gemini mcp add --scope user horoshop {line} -- --tools compact

Cursor, Windsurf and most other programs: put this into the JSON file with their settings

{json:#}

With \"--tools compact\" the model sees 3 tools that reach every operation, not the whole list.
Claude does not need it: it loads the tools on demand.

What the AI may do in each store: {line} access
One program can have less: add \"--access read\" to its line, in JSON \"--access\", \"read\".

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
        let t = text(path);
        let one = &block(&t)["mcpServers"]["horoshop"];
        assert_eq!((&one["command"], &one["args"]), (&json!(path), &json!(["--tools", "compact"])));
        assert!(t.contains(&format!("horoshop -- \"{path}\"")), "a path with a space needs quotes in a terminal: {t}");
        assert!(text("/bin/horoshop-mcp").contains("horoshop -- /bin/horoshop-mcp\n"));
    }

    #[test]
    fn the_path_of_the_program_is_full() {
        assert!(std::path::Path::new(&program()).is_absolute());
    }
}
