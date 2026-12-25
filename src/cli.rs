//! The command line: the options and the commands for a person in a terminal.

use crate::agents;
use crate::config::{self, Config, Overrides};
use crate::error::{Error, Kind, Result, bad_args, internal};
use crate::hub::Hub;
use crate::{connect, docs, login, mcp, ops, rules_page};
use serde_json::{Map, Value};
use std::path::Path;

mod rights;

const HELP: &str = "\
horoshop-mcp: a fast MCP server for Horoshop stores

Usage:
  horoshop-mcp [options]                      Serve MCP over stdio. An MCP client starts it
  horoshop-mcp login [name] [address]         Add a store: opens a page on this computer
  horoshop-mcp connect                        Print what to write in Claude, Cursor and other programs
  horoshop-mcp doctor                         Check the settings and the access to every store
  horoshop-mcp agents                         Open a page: what each agent and each tool may do
  horoshop-mcp agent [name] [rule]            The same in the terminal: show, make or change an agent
  horoshop-mcp access [store] [rule]          What every AI may do in a store
  horoshop-mcp ops [words]                    List the operations, or find them by words
  horoshop-mcp call <operation> ['<json>']    Run one operation and print the answer

Options:
  --tools <set>      What the client sees: all (default), compact, or groups and names:
                     orders,catalog. compact is 3 tools that reach every operation
  --agent <name>     The AI works as this agent and gets its rights
  --access <rule>    A limit for this program only
  --read-only        The same as --access read
  --store <name>     The store for the calls that do not name one
  --stores <file>    JSON file with the stores instead of the usual one
  -h, --help         This text
  -V, --version      The version

A rule is a level for the whole store, then the exceptions for sections and tools:
  read,content:write                    reads everything, changes only pages and SEO
  full,orders:read                      does everything, but never changes an order
  write,admin_banner_create:off         one tool is closed
  off,admin_blog_*:write                only the blog
Levels: off, read, write-only, write (changes, deletes nothing), full (also deletes).
Sections: orders, customers, products, content, design, settings. Tools: horoshop-mcp ops.
A rule without the first level changes only what it names: horoshop-mcp agent bot orders:off
The store, the agent and the program can each have a rule. The lowest one wins.

The environment has the same settings: HOROSHOP_TOOLS, HOROSHOP_AGENT, HOROSHOP_ACCESS,
HOROSHOP_READ_ONLY, HOROSHOP_DEFAULT_STORE, HOROSHOP_STORES_FILE. An option is stronger.";

#[derive(Debug, PartialEq)]
enum Command {
    Serve,
    Login {
        name: Option<String>,
        address: Option<String>,
    },
    Connect,
    Doctor,
    /// The words after the command: the store, then the rule.
    Access(Vec<String>),
    /// The name of an agent, then the rule.
    Agent(Vec<String>),
    Agents,
    Ops {
        words: String,
        markdown: bool,
    },
    Call {
        op: String,
        args: Option<String>,
    },
    #[cfg(debug_assertions)]
    Raw(Vec<String>),
    Help,
    Version,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<(Command, Overrides)> {
    let (mut o, mut words, mut markdown) = (Overrides::default(), Vec::new(), false);
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        if !a.starts_with('-') {
            words.push(a);
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a, None),
        };
        let mut value = || inline.clone().or_else(|| args.next()).filter(|v| !v.is_empty()).ok_or_else(|| usage(format!("{name} needs a value")));
        match name.as_str() {
            "-h" | "--help" => return Ok((Command::Help, o)),
            "-V" | "-v" | "--version" => return Ok((Command::Version, o)),
            "--tools" => o.tools = Some(value()?),
            "--store" => o.store = Some(value()?),
            "--stores" => o.stores_file = Some(value()?),
            "--access" => o.access = Some(value()?),
            "--agent" => o.agent = Some(value()?),
            "--read-only" => o.read_only = true,
            "--markdown" => markdown = true,
            _ => return Err(usage(format!("There is no option {name}"))),
        }
    }
    let mut words = words.into_iter();
    let command = match words.next().as_deref() {
        None | Some("serve" | "stdio") => Command::Serve,
        Some("login") => Command::Login { name: words.next(), address: words.next() },
        Some("connect") => Command::Connect,
        Some("doctor") => Command::Doctor,
        Some("access") => Command::Access(words.by_ref().collect()),
        Some("agent") => Command::Agent(words.by_ref().collect()),
        Some("agents") => Command::Agents,
        Some("ops") => Command::Ops { words: words.by_ref().collect::<Vec<_>>().join(" "), markdown },
        Some("call") => Command::Call { op: words.next().ok_or_else(|| usage("call needs the name of an operation"))?, args: words.next() },
        Some("help") => Command::Help,
        #[cfg(debug_assertions)]
        Some("raw") => Command::Raw(words.by_ref().collect()),
        Some(w) => return Err(usage(format!("There is no command «{w}»"))),
    };
    match words.next() {
        Some(w) => Err(usage(format!("«{w}» is one word too many"))),
        None => Ok((command, o)),
    }
}

fn usage(m: impl Into<String>) -> Error {
    bad_args(m).hint("horoshop-mcp --help")
}

pub async fn run(args: impl IntoIterator<Item = String>) -> Result<()> {
    let (command, o) = parse(args)?;
    match command {
        Command::Serve => mcp::serve(Hub::new(Config::load(&o)?)?).await.map_err(|e| internal(e.to_string())),
        Command::Login { name, address } => login::run(name.as_deref(), address.as_deref()).await,
        Command::Connect => {
            // A wrong name is an error here and not in the AI program.
            let agent = o.agent.as_deref().map(|name| agents::find(&agents::file(), name)).transpose()?;
            print!("{}", connect::text(&connect::program(), agent.as_ref().map(|a| a.name.as_str())));
            Ok(())
        }
        Command::Doctor => doctor(&o).await,
        Command::Access(words) => rights::access(&Config::without_agent(&o)?, &words),
        Command::Agent(words) => rights::agent(&words, o.store.as_deref(), &Config::without_agent(&o)?.stores),
        Command::Agents => {
            rights::a_person_is_here("The page can give an AI more rights")?;
            rules_page::run(&Config::without_agent(&o)?).await
        }
        Command::Ops { markdown: true, .. } => {
            print!("{}", docs::operations());
            Ok(())
        }
        Command::Ops { words, .. } => {
            list(&words);
            Ok(())
        }
        Command::Call { op, args } => call(&o, &op, args.as_deref()).await,
        #[cfg(debug_assertions)]
        Command::Raw(a) => crate::raw::run(&Config::load(&o)?, &a).await,
        Command::Help => {
            println!("{HELP}");
            Ok(())
        }
        Command::Version => {
            println!("horoshop-mcp {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    }
}

async fn call(o: &Overrides, op: &str, args: Option<&str>) -> Result<()> {
    let args: Map<String, Value> = match args {
        Some(t) => serde_json::from_str(t)
            .map_err(|e| bad_args(format!("The arguments are not a JSON object: {e}")).hint("horoshop-mcp call orders_get '{\"limit\":1}'"))?,
        None => Map::new(),
    };
    let hub = Hub::new(Config::load(o)?)?;
    let r = hub.call(op, args).await?;
    println!("{}", hub.render(&r));
    Ok(())
}

fn list(words: &str) {
    if words.is_empty() {
        let mut group = "";
        for op in ops::all() {
            if op.group != group {
                group = op.group;
                println!("\n{} ({group})", docs::title(group));
            }
            println!("  {:<44} {}", op.name.trim_start_matches("horoshop_"), op.title);
        }
        return;
    }
    for op in ops::search::search(words, None, 8) {
        println!("{}\n    {}\n", op.signature(), op.about);
    }
}

fn no_store() -> Error {
    Error::new(Kind::Config, "There is no store yet").hint("horoshop-mcp login")
}

/// Says in words what works and what does not. Fails when a store has a problem.
async fn doctor(o: &Overrides) -> Result<()> {
    let conf = Config::load(o)?;
    println!("horoshop-mcp {}", env!("CARGO_PKG_VERSION"));
    println!("Stores come from {}", conf.source);
    if config::others_can_read(Path::new(&conf.source)) {
        println!("⚠️  Other users of this computer can read this file. Close it: chmod 600 {}", conf.source);
    }
    let hub = Hub::new(conf)?;
    let tools = mcp::tools(&hub);
    let bytes: usize = tools.iter().map(|t| t.to_string().len()).sum();
    println!("Tools: {} ({} KB)", tools.len(), bytes / 1000);
    if let Some(name) = hub.agent() {
        println!("The agent: {name}");
    }
    if hub.stores().is_empty() {
        return Err(no_store());
    }
    let v = hub.call("horoshop_check_auth", Map::new()).await?.value;
    let mut bad = 0;
    for (s, conf) in v["stores"].as_array().into_iter().flatten().zip(hub.stores()) {
        println!("\n{} {}", conf.name, conf.base);
        println!("  Access of the AI: {}", hub.rights(conf));
        for (what, r) in [("Public API ", &s["api"]), ("Admin panel", &s["adminPanel"])] {
            if r["ok"] == true {
                println!("  ✅ {what} {} ms{}", r["ms"], r["role"].as_str().map(|x| format!(", role {x}")).unwrap_or_default());
            } else {
                bad += 1;
                println!("  ❌ {what} {}{}", r["message"].as_str().unwrap_or("no answer"), r["hint"].as_str().map(|h| format!(". {h}")).unwrap_or_default());
            }
        }
    }
    if bad > 0 {
        return Err(Error::new(Kind::Config, format!("Problems: {bad}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str) -> Result<(Command, Overrides)> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn a_client_starts_the_server_with_or_without_options() {
        assert_eq!(p("").unwrap().0, Command::Serve);
        let (c, o) = p("--tools compact,orders --read-only --store=shop --access read,seo:write").unwrap();
        assert_eq!((c, o.tools.as_deref(), o.read_only, o.store.as_deref()), (Command::Serve, Some("compact,orders"), true, Some("shop")));
        assert_eq!(o.access.as_deref(), Some("read,seo:write"));
        assert_eq!(p("serve --stores /tmp/s.json").unwrap().1.stores_file.as_deref(), Some("/tmp/s.json"));
    }

    #[test]
    fn a_wrong_line_is_an_error_and_not_a_silent_server() {
        for line in ["--tool compact", "server", "--tools", "call", "doctor now", "--store="] {
            assert_eq!(p(line).unwrap_err().kind, Kind::BadArgs, "{line}");
        }
    }

    #[test]
    fn commands_of_a_person() {
        assert_eq!(p("ops знайти замовлення").unwrap().0, Command::Ops { words: "знайти замовлення".into(), markdown: false });
        assert_eq!(p("call orders_get {}").unwrap().0, Command::Call { op: "orders_get".into(), args: Some("{}".into()) });
        assert_eq!(p("login shop https://a.ua").unwrap().0, Command::Login { name: Some("shop".into()), address: Some("https://a.ua".into()) });
        assert_eq!(p("call x --help").unwrap().0, Command::Help);
        assert_eq!(p("agent support full,orders:read").unwrap().0, Command::Agent(vec!["support".into(), "full,orders:read".into()]));
        let (command, o) = p("agent support orders:off --store shop").unwrap();
        assert_eq!((command, o.store.as_deref()), (Command::Agent(vec!["support".into(), "orders:off".into()]), Some("shop")));
        assert_eq!(p("--agent support --tools compact").unwrap().1.agent.as_deref(), Some("support"));
    }
}
