//! Who sets the limits of an AI: the program that starts this server, the agent
//! with its own rule, and the owner of the store. The lowest limit wins.
//!
//! An agent is a name and a rule in a file without secrets:
//! `{"support": {"access": "read,orders:write", "stores": {"shop": "off"}}}`.

use crate::access::{Level, Rights};
use crate::config::{self, StoreConf, write_private};
use crate::error::{Error, Kind, Result, not_found};
use serde_json::{Map, Value, json};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub name: String,
    /// The rule for every store.
    pub access: Rights,
    /// Another rule for some of the stores.
    pub stores: Vec<(String, Rights)>,
}

impl Agent {
    pub fn rights(&self, store: &str) -> &Rights {
        self.stores.iter().find(|(s, _)| s == store).map_or(&self.access, |(_, r)| r)
    }

    fn to_json(&self) -> Value {
        let mut v = json!({ "access": self.access.to_string() });
        if !self.stores.is_empty() {
            v["stores"] = self.stores.iter().map(|(s, r)| (s.clone(), json!(r.to_string()))).collect::<Map<_, _>>().into();
        }
        v
    }
}

pub fn file() -> PathBuf {
    std::env::var("HOROSHOP_AGENTS_FILE").ok().filter(|p| !p.trim().is_empty()).map_or_else(|| config::config_dir().join("agents.json"), PathBuf::from)
}

pub fn parse(text: &str, source: &str) -> Result<Vec<Agent>> {
    let bad = |m: String| Error::new(Kind::Config, format!("{source}: {m}"));
    let root: Map<String, Value> = serde_json::from_str(text).map_err(|e| bad(format!("not an object «name → rule» ({e})")))?;
    let rule = |v: &Value, whose: &str| {
        let text = v.as_str().ok_or_else(|| bad(format!("{whose} has no text in «access»")))?;
        Rights::parse(text).map_err(|e| Error { message: format!("{source}: {whose}: {}", e.message), ..e })
    };
    let one = |(name, v): (&String, &Value)| {
        let whose = format!("the agent «{name}»");
        let access = rule(if v.is_string() { v } else { &v["access"] }, &whose)?;
        let stores = v["stores"].as_object().into_iter().flatten();
        let stores = stores.map(|(s, r)| Ok((s.clone(), rule(r, &format!("{whose}, the store «{s}»"))?))).collect::<Result<Vec<_>>>()?;
        Ok(Agent { name: name.clone(), access, stores })
    };
    root.iter().map(one).collect()
}

/// Every agent of the user. No file means that there are none.
pub fn all(path: &Path) -> Result<Vec<Agent>> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text, &path.display().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(Error::new(Kind::Config, format!("Cannot read {}: {e}", path.display()))),
    }
}

/// An agent that nobody made gets nothing: a wrong name must not open a store.
pub fn find(path: &Path, name: &str) -> Result<Agent> {
    let all = all(path)?;
    let names = all.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
    let known = if names.is_empty() { "There are no agents yet".to_string() } else { format!("Agents: {names}") };
    let lost = || not_found(format!("There is no agent «{name}»")).hint(format!("{known}. A person makes one in a terminal: horoshop-mcp agent {name} read"));
    all.iter().find(|a| a.name == name).cloned().ok_or_else(lost)
}

pub fn check_name(name: &str) -> Result<()> {
    let ok = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    if name.is_empty() || name.chars().count() > 40 || !name.chars().all(ok) || name.starts_with('-') {
        return Err(Error::new(Kind::Config, format!("«{name}» is not a name for an agent")).hint("Letters, digits, - and _, without spaces: support"));
    }
    Ok(())
}

fn edit(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> Result<()> {
    // A file with a mistake stays as it is: the parse says where the mistake is.
    all(path)?;
    let mut root: Map<String, Value> = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    change(&mut root);
    let text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    write_private(path, text.as_bytes()).map_err(|e| Error::new(Kind::Config, format!("Cannot write {}: {e}", path.display())))
}

pub fn save(path: &Path, a: &Agent) -> Result<()> {
    check_name(&a.name)?;
    edit(path, |root| {
        root.insert(a.name.clone(), a.to_json());
    })
}

pub fn remove(path: &Path, name: &str) -> Result<()> {
    find(path, name)?;
    edit(path, |root| {
        root.remove(name);
    })
}

/// Who set a limit.
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    Program,
    Agent(String),
    Store(String),
}

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Who::Program => f.write_str("This AI program"),
            Who::Agent(name) => write!(f, "The agent «{name}»"),
            Who::Store(name) => write!(f, "An AI in the store «{name}»"),
        }
    }
}

impl Who {
    /// Where a person changes it.
    pub fn place(&self) -> String {
        let terminal = "Only a person can change it, in a terminal: horoshop-mcp";
        match self {
            Who::Program => "The limit is in the settings of the AI program: --access, HOROSHOP_ACCESS or --read-only. In Claude Desktop: Settings, Desktop app, Extensions, this extension".into(),
            Who::Agent(name) => format!("{terminal} agent {name}"),
            Who::Store(name) => format!("{terminal} access {name}"),
        }
    }
}

/// The limits of this server. A person can change a rule while an AI works, so the next
/// call reads a new file again. A broken or lost file closes the store.
pub struct Limits {
    program: Rights,
    agent: Option<Agent>,
    stores: Vec<(String, Rights)>,
    /// The file with the stores and the file with the agents, when the rules come from there.
    files: [Option<PathBuf>; 2],
    seen: [Option<SystemTime>; 2],
}

impl Limits {
    pub fn new(program: Rights, stores: &[StoreConf], agent: Option<Agent>, files: [Option<PathBuf>; 2]) -> Limits {
        let seen = times(&files);
        Limits { program, agent, stores: access_of(stores), files, seen }
    }

    pub fn agent(&self) -> Option<&str> {
        self.agent.as_ref().map(|a| a.name.as_str())
    }

    fn refresh(&mut self) -> Result<()> {
        let now = times(&self.files);
        if now == self.seen {
            return Ok(());
        }
        let closed = |e: Error| Error::new(Kind::Config, format!("The rules of the access changed and this server cannot read them: {e}"));
        if let Some(path) = &self.files[0] {
            let text = fs::read_to_string(path).map_err(|e| closed(Error::new(Kind::Config, format!("{}: {e}", path.display()))))?;
            self.stores = access_of(&config::parse_stores(&text, &path.display().to_string()).map_err(closed)?);
        }
        if let (Some(path), Some(a)) = (&self.files[1], &self.agent) {
            self.agent = Some(find(path, &a.name).map_err(closed)?);
        }
        self.seen = now;
        Ok(())
    }

    /// Every limit for one store and who set it.
    pub fn of(&mut self, store: &str) -> Result<Vec<(Who, Rights)>> {
        self.refresh()?;
        let mut out = vec![(Who::Program, self.program.clone())];
        out.extend(self.agent.as_ref().map(|a| (Who::Agent(a.name.clone()), a.rights(store).clone())));
        let own = self.stores.iter().find(|(s, _)| s == store).map_or(Rights::same(Level::OFF), |(_, r)| r.clone());
        out.push((Who::Store(store.into()), own));
        Ok(out)
    }
}

fn access_of(stores: &[StoreConf]) -> Vec<(String, Rights)> {
    stores.iter().map(|s| (s.name.clone(), s.access.clone())).collect()
}

fn times(files: &[Option<PathBuf>; 2]) -> [Option<SystemTime>; 2] {
    [0, 1].map(|i| files[i].as_ref().and_then(|p| fs::metadata(p).and_then(|m| m.modified()).ok()))
}
