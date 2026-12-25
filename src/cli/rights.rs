//! The commands for the rights: what every AI may do in a store, and the agents.

use super::{no_store, usage};
use crate::access::{Level, Rights, Section, State};
use crate::agents::{self, Agent};
use crate::config::{self, Config, StoreConf};
use crate::docs;
use crate::error::{Error, Kind, Result, internal};
use crate::ops;
use std::io::{IsTerminal, stdin};
use std::path::Path;

const AT_ONCE: &str = "It works from the next call. A tool that was closed appears in the AI program after a restart";

/// Shows what every AI may do in the stores, or changes it for one of them.
pub fn access(conf: &Config, words: &[String]) -> Result<()> {
    if conf.stores.is_empty() {
        return Err(no_store());
    }
    let named = words.first().and_then(|w| conf.stores.iter().find(|s| &s.name == w));
    let rule = &words[usize::from(named.is_some())..];
    // One store needs no name.
    let store = named.or_else(|| conf.stores.first().filter(|_| conf.stores.len() == 1));
    match store {
        Some(s) if rule.is_empty() => {
            println!("Every AI in the store {} {}: {}\n", s.name, s.base, s.access);
            show_rule(&s.access);
            println!("\nChange it: horoshop-mcp access {} read,content:write", s.name);
            println!("An agent with its own rights: horoshop-mcp agents");
        }
        Some(s) => {
            let new = set_access(Path::new(&conf.source), s, &rule.join(","), &a_person_agrees)?;
            println!("Every AI in the store {}: {new}. {AT_ONCE}", s.name);
        }
        None if rule.is_empty() => conf.stores.iter().for_each(|s| println!("{:<20} {:<32} {}", s.name, s.base, s.access)),
        None => return Err(usage(format!("Say which store: {}", config::names(&conf.stores)))),
    }
    Ok(())
}

/// Shows the agents, or makes, changes and removes one of them.
pub fn agent(words: &[String], store: Option<&str>, stores: &[StoreConf]) -> Result<()> {
    let path = agents::file();
    let Some((name, rule)) = words.split_first() else {
        let all = agents::all(&path)?;
        all.iter().for_each(|a| println!("{:<20} {}", a.name, a.access));
        if all.is_empty() {
            println!("There are no agents yet. Make one: horoshop-mcp agent support full,orders:read");
        }
        println!("\nThe same on a page, tool by tool: horoshop-mcp agents");
        return Ok(());
    };
    match rule.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => show_agent(&agents::find(&path, name)?, stores),
        ["tools"] => show_tools(agents::find(&path, name)?.rights(store.unwrap_or(""))),
        ["remove"] => {
            agents::remove(&path, name)?;
            println!("The agent {name} is gone. A program that works as this agent does not reach a store any more");
        }
        _ => {
            let (new, is_new) = set_agent(&path, name, &rule.join(","), store, &a_person_agrees)?;
            let place = store.map(|s| format!(" in the store {s}")).unwrap_or_default();
            match is_new {
                true => println!("The agent {name}{place}: {new}\nUse it: horoshop-mcp connect --agent {name}"),
                false => println!("The agent {name}{place}: {new}. {AT_ONCE}"),
            }
        }
    }
    Ok(())
}

fn show_rule(r: &Rights) {
    for s in Section::ALL {
        println!("  {:<10} {:<11} {}", s.name(), r.level(*s).name(), s.about());
    }
    if !r.tools().is_empty() {
        println!("\n  Tools with their own level:");
        r.tools().iter().for_each(|(name, l)| println!("  {name:<36} {}", l.name()));
    }
    let count = |s: State| ops::all().filter(|o| r.state(o) == s).count();
    println!("\nTools: {} work, {} only show a plan, {} are closed", count(State::Works) + count(State::Blind), count(State::PlanOnly), count(State::Closed));
}

fn show_agent(a: &Agent, stores: &[StoreConf]) {
    println!("The agent {}: {}\n", a.name, a.access);
    show_rule(&a.access);
    a.stores.iter().for_each(|(s, r)| println!("In the store {s} it has another rule: {r}"));
    stores.iter().filter(|s| s.access != Rights::FULL).for_each(|s| println!("The store {} limits every AI: {}", s.name, s.access));
    println!("\nTool by tool: horoshop-mcp agent {} tools", a.name);
    println!("Change it:    horoshop-mcp agent {} orders:read", a.name);
    println!("Use it:       horoshop-mcp connect --agent {}", a.name);
}

fn show_tools(r: &Rights) {
    let mut group = "";
    for op in ops::all() {
        if op.group != group {
            group = op.group;
            println!("\n{} ({group})", docs::title(group));
        }
        let state = match r.state(op) {
            State::Works => "works",
            State::Blind => "no plan",
            State::PlanOnly => "only plan",
            State::Closed => "closed",
        };
        println!("  {state:<10} {:<36} {}", op.short(), op.title);
    }
}

type Agree<'a> = &'a dyn Fn(&str) -> Result<()>;

fn set_access(path: &Path, s: &StoreConf, rule: &str, agree: Agree) -> Result<Rights> {
    if !path.is_file() {
        return Err(
            Error::new(Kind::Config, format!("The stores come from {}, not from a file", path.display())).hint("Set the access there, or set HOROSHOP_ACCESS")
        );
    }
    let new = s.access.change(rule)?;
    if !new.within(&s.access) {
        agree(&format!("Every AI gets more rights in the store «{}»: {} → {new}", s.name, s.access))?;
    }
    config::save_access(path, &s.name, &new)?;
    Ok(new)
}

/// Gives the new rule, and true for an agent that was not there.
fn set_agent(path: &Path, name: &str, rule: &str, store: Option<&str>, agree: Agree) -> Result<(Rights, bool)> {
    let old = agents::all(path)?.into_iter().find(|a| a.name == name);
    let is_new = old.is_none();
    // A new agent for one store gets nothing in the others.
    let mut a = old.unwrap_or(Agent { name: name.into(), access: Rights::same(Level::OFF), stores: Vec::new() });
    let was = a.rights(store.unwrap_or("")).clone();
    let new = if is_new { Rights::parse(rule)? } else { was.change(rule)? };
    if !is_new && !new.within(&was) {
        agree(&format!("The agent «{name}» gets more rights: {was} → {new}"))?;
    }
    match store {
        Some(s) => {
            a.stores.retain(|(n, _)| n != s);
            a.stores.push((s.into(), new.clone()));
        }
        None => a.access = new.clone(),
    }
    agents::save(path, &a)?;
    Ok((new, is_new))
}

/// An AI with a terminal can run these commands too, and it must not open a store for itself.
fn a_person_agrees(what: &str) -> Result<()> {
    let mut answer = String::new();
    if stdin().is_terminal() {
        eprint!("{what}. Do you agree? yes or no: ");
        stdin().read_line(&mut answer).map_err(|e| internal(e.to_string()))?;
    }
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" | "так" | "да" => Ok(()),
        _ => Err(Error::new(Kind::Denied, format!("{what}. Nobody agreed, nothing changed")).hint("A person runs this command in a terminal and answers yes")),
    }
}

pub fn a_person_is_here(why: &str) -> Result<()> {
    if stdin().is_terminal() {
        return Ok(());
    }
    Err(Error::new(Kind::Denied, format!("{why}, so only a person opens it")).hint("Run this command in a terminal"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::PathBuf;

    fn file(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("horoshop-mcp-cli-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.json"), text).unwrap();
        dir.join("f.json")
    }

    fn nobody(what: &str) -> Result<()> {
        Err(Error::new(Kind::Denied, what))
    }

    #[test]
    fn an_agent_starts_with_a_whole_rule_and_then_changes_in_parts() {
        let path = file("agent", "{}");
        let set = |rule: &str, store: Option<&str>| set_agent(&path, "bot", rule, store, &nobody).map(|(r, new)| (r.to_string(), new));
        assert!(set("orders:read", None).is_err() && agents::all(&path).unwrap().is_empty(), "nobody said what the rest is");
        assert_eq!(set("full,orders:read", None).unwrap(), ("full,orders:read".into(), true));
        assert_eq!(set("admin_banner_create:off customers:off", None).unwrap().0, "full,orders:read,customers:off,admin_banner_create:off");
        assert_eq!(set("off,products:read", Some("shop")).unwrap(), ("off,products:read".into(), false));
        let a = agents::find(&path, "bot").unwrap();
        assert_eq!(
            (a.rights("shop").to_string(), a.rights("other").to_string()),
            ("off,products:read".into(), "full,orders:read,customers:off,admin_banner_create:off".into())
        );
    }

    #[test]
    fn a_new_agent_for_one_store_gets_nothing_in_the_others() {
        let path = file("one", "{}");
        set_agent(&path, "bot", "write", Some("shop"), &nobody).unwrap();
        let a = agents::find(&path, "bot").unwrap();
        assert_eq!((a.rights("shop").to_string(), a.rights("other").to_string()), ("write".into(), "off".into()));
    }

    #[test]
    fn only_a_person_gives_more_rights() {
        let path = file("more", r#"{"bot":"full,orders:read,admin_banner_create:off"}"#);
        let asked = RefCell::new(Vec::new());
        let yes = |what: &str| {
            asked.borrow_mut().push(what.to_string());
            Ok(())
        };
        for more in ["orders:write", "full", "admin_banner_create:default", "admin_order_update:write"] {
            assert_eq!(set_agent(&path, "bot", more, None, &nobody).unwrap_err().kind, Kind::Denied, "{more}");
        }
        assert_eq!(agents::find(&path, "bot").unwrap().access.to_string(), "full,orders:read,admin_banner_create:off", "nothing changed");
        for less in ["products:read", "orders:off", "*_delete:off"] {
            set_agent(&path, "bot", less, None, &yes).unwrap();
        }
        assert!(asked.borrow().is_empty(), "less needs no question: {asked:?}");
        set_agent(&path, "bot", "orders:write", None, &yes).unwrap();
        assert!(asked.borrow()[0].contains("The agent «bot» gets more rights"));
    }

    #[test]
    fn the_limit_of_a_store_changes_in_its_file() {
        let path = file("store", r#"{"shop":{"baseUrl":"shop.ua","access":"write"}}"#);
        let shop = || config::parse_stores(&std::fs::read_to_string(&path).unwrap(), "x").unwrap().remove(0);
        assert_eq!(set_access(&path, &shop(), "full", &nobody).unwrap_err().kind, Kind::Denied);
        set_access(&path, &shop(), "orders:read", &nobody).unwrap();
        assert_eq!(shop().access.to_string(), "write,orders:read");
        assert_eq!(set_access(Path::new("HOROSHOP_STORES"), &shop(), "read", &nobody).unwrap_err().kind, Kind::Config);
    }
}
