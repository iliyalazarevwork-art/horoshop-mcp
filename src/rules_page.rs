//! `horoshop-mcp agents`: a page on this computer where a person says what each agent
//! may do in the store, down to one tool. The page asks this program what a choice
//! changes, so the rules are only in `access.rs`.

use crate::access::{Level, Rights, Section, State};
use crate::agents::{self, Agent};
use crate::config::{self, Config, StoreConf};
use crate::connect;
use crate::error::{Error, Kind, Result};
use crate::net::body::query_encode;
use crate::ops::{self, Access, Op, uk};
use crate::web::{Page, Request, esc};
use serde_json::{Map, Value, json};
use std::fmt::Write;
use std::path::PathBuf;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(60 * 60);

/// The files with the rules. The page reads them again for every answer.
struct Files {
    agents: PathBuf,
    stores: PathBuf,
}

/// Whose rule the page shows.
#[derive(Debug, Clone, PartialEq)]
enum Whose {
    New,
    /// The second part: only in this store.
    Agent(String, Option<String>),
    /// The limit of a store for every AI.
    Store(String),
}

pub async fn run(conf: &Config) -> Result<()> {
    let page = Page::open("say what each agent may do").await?;
    eprintln!("It works until you press Ctrl+C here");
    let files = Files { agents: agents::file(), stores: PathBuf::from(&conf.source) };
    while let Ok(r) = tokio::time::timeout(WAIT, page.next()).await {
        answer(r, &files).await;
    }
    Ok(())
}

async fn answer(r: Request, files: &Files) {
    let view = match View::load(files) {
        Ok(v) => v,
        Err(e) => return r.html(&format!("{STYLE}<main class=alone><div class=err role=alert>{}</div></main>", esc(&in_words(&e)))).await,
    };
    let whose = view.whose(&r);
    if !r.post {
        let html = view.page(&whose, None, "", &note("ok", done(r.get("done"))));
        return r.html_with_script(&html).await;
    }
    if !r.get("check").is_empty() {
        let v = view.typed(&r, &whose).map_or_else(|e| json!({ "error": in_words(&e) }), |rights| states(&rights));
        return r.json(&v).await;
    }
    let next = if r.get("remove").is_empty() { view.save(&r, &whose, files) } else { remove(&whose, files) };
    match next {
        Ok(next) => r.go(&next).await,
        Err(e) => {
            let html = view.page(&whose, view.typed(&r, &whose).ok(), r.get("name"), &note("err", &in_words(&e)));
            r.html_with_script(&html).await;
        }
    }
}

fn in_words(e: &Error) -> String {
    format!("{}. {}", e.message, e.hint.as_deref().unwrap_or(""))
}

fn note(kind: &str, text: &str) -> String {
    let role = if kind == "err" { "alert" } else { "status" };
    if text.is_empty() { String::new() } else { format!("<div class={kind} role={role}>{}</div>", esc(text)) }
}

/// What a person reads after a save. The address of the page has the word.
fn done(word: &str) -> &'static str {
    match word {
        "made" => "Агента створено. Тепер підключіть його до програми зі ШІ: команда внизу сторінки.",
        "saved" => "Збережено. Права діють з наступної дії ШІ.",
        "removed" => "Агента видалено. Програма, яка працювала від його імені, більше не відкриє магазин.",
        _ => "",
    }
}

/// The form as a rule: the level of the store, of the sections, of the tools.
fn rule_of(r: &Request) -> Result<Rights> {
    let mut rule = r.text("main");
    for start in ["s.", "t."] {
        for (name, level) in r.starting(start).filter(|(_, l)| !l.is_empty()) {
            let _ = write!(rule, ",{name}:{level}");
        }
    }
    Rights::parse(&rule)
}

/// Gives the next address of the page, as `save` does.
fn remove(whose: &Whose, files: &Files) -> Result<String> {
    let Whose::Agent(name, _) = whose else { return Err(Error::new(Kind::Config, "Видалити можна лише агента")) };
    agents::remove(&files.agents, name)?;
    Ok("new=1&done=removed".into())
}

/// What every tool can do under this rule, for the page.
fn states(r: &Rights) -> Value {
    let tools: Map<String, Value> = ops::all().map(|o| (o.short().to_string(), json!(state_of(r.state(o)).0))).collect();
    json!({ "tools": tools, "rule": r.to_string() })
}

/// The key for the page and the words for a person.
fn state_of(s: State) -> (&'static str, &'static str) {
    match s {
        State::Works => ("works", "працює"),
        State::Blind => ("blind", "без плану"),
        State::PlanOnly => ("plan", "лише план"),
        State::Closed => ("closed", "закрито"),
    }
}

/// The levels for a person: the name and what it means.
const LEVELS: &[(Level, &str, &str)] = &[
    (Level::OFF, "Закрито", "ШІ не бачить даних і нічого не змінює."),
    (Level::READ, "Тільки читає", "Бачить дані й показує план зміни. Нічого не змінює."),
    (Level::WRITE_ONLY, "Тільки записує", "Змінює, але не бачить даних магазину."),
    (Level::WRITE, "Читає і змінює", "Усе, крім видалення."),
    (Level::FULL, "Читає, змінює, видаляє", "Без обмежень."),
];

const SECTIONS: &[(Section, &str, &str)] = &[
    (Section::Orders, "Замовлення", "Разом з іменем, телефоном і адресою покупця. Статуси, звіти, кошик"),
    (Section::Customers, "Покупці", "Покупці, групи, рівні цін, купони, відгуки, запити на дзвінок"),
    (Section::Products, "Товари", "Ціни, залишки, фото, бренди, характеристики, фіди маркетплейсів"),
    (Section::Content, "Контент і SEO", "Сторінки, категорії, блог, банери, фільтри, SEO, редиректи"),
    (Section::Design, "Дизайн", "Вигляд магазину і власний CSS"),
    (Section::Settings, "Налаштування", "Магазин, оплата, доставка, валюти, мови, скрипти, вебхуки"),
];

type Choice = (Level, &'static str);

fn levels() -> Vec<Choice> {
    LEVELS.iter().map(|(l, title, _)| (*l, *title)).collect()
}

/// The choices that make a difference for this tool.
fn choices(op: &Op, now: Option<Level>) -> Vec<Choice> {
    let mut list = vec![(Level::OFF, "Закрито")];
    if op.access != Access::Read && op.has_plan() {
        list.push((Level::READ, if op.works_with_any() { "Тільки читає" } else { "Лише план" }));
    }
    match op.access {
        // The first choice of a shared tool is already the most that it can get. A person can
        // write one more level in a terminal: the page keeps it.
        _ if is_shared(op) => list.extend(levels().into_iter().filter(|(l, _)| now == Some(*l) && !matches!(*l, Level::OFF | Level::READ))),
        Access::Read => list.push((Level::READ, "Дозволено")),
        Access::Delete => list.push((Level::FULL, "Дозволено")),
        _ => list.extend([(Level::WRITE_ONLY, "Тільки записує"), (Level::WRITE, "Дозволено")]),
    }
    list
}

/// A tool without a section of its own.
fn is_shared(op: &Op) -> bool {
    op.works_with_any() || op.always().is_empty()
}

/// `first` is the choice without a level.
fn options(list: &[Choice], first: Option<&str>, now: Option<Level>) -> String {
    let on = |yes: bool| if yes { " selected" } else { "" };
    let first = first.map(|t| format!("<option value=''{}>{t}</option>", on(now.is_none()))).unwrap_or_default();
    // A rule can have a level that is more than this tool needs: the page shows the nearest choice.
    let near = now.map(|l| list.iter().rev().map(|(x, _)| *x).find(|x| l.has(*x)).unwrap_or(Level::OFF));
    list.iter().fold(first, |s, (l, t)| s + &format!("<option value={}{}>{t}</option>", l.name(), on(near == Some(*l))))
}

struct View {
    agents: Vec<Agent>,
    stores: Vec<StoreConf>,
}

impl View {
    fn load(files: &Files) -> Result<View> {
        let text = std::fs::read_to_string(&files.stores).unwrap_or_else(|_| "{}".into());
        Ok(View { agents: agents::all(&files.agents)?, stores: config::parse_stores(&text, &files.stores.display().to_string())? })
    }

    fn agent(&self, name: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.name == name)
    }

    /// Whose rule the address names. A name that is not there leads to a new agent.
    fn whose(&self, r: &Request) -> Whose {
        let (agent, store) = (r.text("agent"), Some(r.text("store")).filter(|n| self.stores.iter().any(|s| s.name == *n)));
        match (self.agent(&agent), store) {
            (Some(_), store) => Whose::Agent(agent, store),
            (None, Some(store)) if agent.is_empty() => Whose::Store(store),
            _ if !agent.is_empty() || !r.get("new").is_empty() => Whose::New,
            _ => self.agents.first().map_or(Whose::New, |a| Whose::Agent(a.name.clone(), None)),
        }
    }

    /// The saved rule. None: this agent has no own rule in this store.
    fn saved(&self, whose: &Whose) -> Option<Rights> {
        match whose {
            Whose::New => Some(Rights::same(Level::READ)),
            Whose::Agent(name, None) => self.agent(name).map(|a| a.access.clone()),
            Whose::Agent(name, Some(store)) => self.agent(name)?.stores.iter().find(|(s, _)| s == store).map(|(_, r)| r.clone()),
            Whose::Store(name) => self.stores.iter().find(|s| s.name == *name).map(|s| s.access.clone()),
        }
    }

    /// The rule of the form. A store without a level of its own has the common rule of the agent.
    fn typed(&self, r: &Request, whose: &Whose) -> Result<Rights> {
        match whose {
            Whose::Agent(name, Some(_)) if r.get("main").is_empty() => {
                self.agent(name).map(|a| a.access.clone()).ok_or_else(|| Error::new(Kind::Config, "Такого агента вже немає"))
            }
            _ => rule_of(r),
        }
    }

    fn save(&self, r: &Request, whose: &Whose, files: &Files) -> Result<String> {
        match whose {
            Whose::New => {
                let name = r.text("name");
                agents::check_name(&name).map_err(|_| Error::new(Kind::Config, "Назва агента: літери, цифри, дефіс, без пробілів"))?;
                if self.agent(&name).is_some() {
                    return Err(Error::new(Kind::Config, format!("Агент «{name}» уже є")));
                }
                agents::save(&files.agents, &Agent { name: name.clone(), access: rule_of(r)?, stores: Vec::new() })?;
                Ok(format!("agent={}&done=made", query_encode(&name)))
            }
            Whose::Agent(name, None) => {
                agents::save(&files.agents, &Agent { access: rule_of(r)?, ..agents::find(&files.agents, name)? })?;
                Ok(format!("agent={}&done=saved", query_encode(name)))
            }
            Whose::Agent(name, Some(store)) => {
                let mut a = agents::find(&files.agents, name)?;
                a.stores.retain(|(s, _)| s != store);
                if !r.get("main").is_empty() {
                    a.stores.push((store.clone(), rule_of(r)?));
                }
                agents::save(&files.agents, &a)?;
                Ok(format!("agent={}&store={}&done=saved", query_encode(name), query_encode(store)))
            }
            Whose::Store(name) => {
                config::save_access(&files.stores, name, &rule_of(r)?)?;
                Ok(format!("store={}&done=saved", query_encode(name)))
            }
        }
    }

    /// `typed` and `name`: what a person entered in a form with a mistake.
    fn page(&self, whose: &Whose, typed: Option<Rights>, name: &str, note: &str) -> String {
        format!("{STYLE}<div class=wrap>{}<main>{note}{}</main></div>{SCRIPT}", self.menu(whose), self.form(whose, typed, name))
    }

    fn menu(&self, whose: &Whose) -> String {
        let link = |key: &str, name: &str, on: bool, r: &Rights| {
            let on = if on { " aria-current=page" } else { "" };
            format!("<a href='?{key}={}'{on}>{}<small>{}</small></a>", query_encode(name), esc(name), short(r))
        };
        let agents: String = self.agents.iter().map(|a| link("agent", &a.name, matches!(whose, Whose::Agent(n, _) if *n == a.name), &a.access)).collect();
        let stores: String = self.stores.iter().map(|s| link("store", &s.name, *whose == Whose::Store(s.name.clone()), &s.access)).collect();
        let stores = if stores.is_empty() { stores } else { format!("<h2>Межа для всіх ШІ</h2>{stores}") };
        let new = if *whose == Whose::New { " aria-current=page" } else { "" };
        format!("<nav><h2>Агенти</h2>{agents}<a class=new href='?new=1'{new}>+ Новий агент</a>{stores}</nav>")
    }

    fn form(&self, whose: &Whose, typed: Option<Rights>, name: &str) -> String {
        let saved = self.saved(whose);
        // The rule of one store can be absent: then the page shows the common one.
        let (own, only) = (saved.is_some(), matches!(whose, Whose::Agent(_, Some(_))));
        let common = || if let Whose::Agent(name, _) = whose { self.agent(name).map(|a| a.access.clone()) } else { None };
        let r = typed.or(saved).or_else(common).unwrap_or(Rights::same(Level::OFF));
        let main = options(&levels(), only.then_some("Як в інших магазинах"), own.then(|| r.main()));
        let help: String = LEVELS.iter().map(|(_, title, about)| format!("<dt>{title}</dt><dd>{about}</dd>")).collect();
        let sections: String = SECTIONS.iter().map(|(s, title, about)| section(&r, *s, title, about)).collect();
        format!(
            "<form name=rules method=post>{}<div class=all><div class=row><label for=main>Увесь магазин<small>Рівень для всього, що не змінено нижче</small></label><select id=main name=main>{main}</select></div>
<details><summary>Що означають рівні</summary><dl>{help}</dl></details></div>
<input type=search id=find placeholder='Знайти: замовлення, банер, ціна' aria-label='Знайти інструмент'>{sections}{}{}<div class=save><p><b id=count></b><code id=rule>{}</code></p><button>Зберегти</button></div></form>{}",
            self.head(whose, name),
            masks(&r),
            shared(&r),
            esc(&r.to_string()),
            after(whose),
        )
    }

    fn head(&self, whose: &Whose, typed: &str) -> String {
        match whose {
            Whose::New => format!(
                "<h1>Новий агент</h1><p>ШІ зі своїми правами: бот для відповідей, помічник для товарів, копірайтер.</p>
<label class=name>Назва агента<input name=name required maxlength=40 placeholder='support' value='{}' autofocus></label>",
                esc(typed)
            ),
            Whose::Agent(name, store) => {
                let tab = |to: Option<&String>, title: &str| {
                    let on = if store.as_ref() == to { " aria-current=page" } else { "" };
                    let more = to.map(|s| format!("&store={}", query_encode(s))).unwrap_or_default();
                    format!("<a href='?agent={}{more}'{on}>{}</a>", query_encode(name), esc(title))
                };
                let tabs: String = self.stores.iter().map(|s| tab(Some(&s.name), &s.name)).collect();
                let tabs = if self.stores.len() > 1 { format!("<div class=tabs>{}{tabs}</div>", tab(None, "Усі магазини")) } else { String::new() };
                format!("<h1>Агент «{}»</h1><p>Що ця програма зі ШІ може робити в магазині.</p>{}{tabs}", esc(name), self.limits(store.as_deref()))
            }
            Whose::Store(name) => {
                format!("<h1>Магазин «{}»</h1><p>Межа для всіх ШІ в цьому магазині. Агент не отримає більше, ніж дозволено тут.</p>", esc(name))
            }
        }
    }

    /// The stores that give an agent less than its own rule.
    fn limits(&self, only: Option<&str>) -> String {
        let one = |s: &StoreConf| {
            let rule = if s.access.is_plain() { format!("«{}»", short(&s.access)) } else { format!("<code>{}</code>", esc(&s.access.to_string())) };
            format!("<p class=limit>Магазин «{}» має межу для всіх ШІ: {rule}. Більше агент не отримає.</p>", esc(&s.name))
        };
        self.stores.iter().filter(|s| s.access != Rights::FULL && only.is_none_or(|o| o == s.name)).map(one).collect()
    }
}

/// How to connect the agent, and how to remove it.
fn after(whose: &Whose) -> String {
    let Whose::Agent(name, _) = whose else { return String::new() };
    let (line, name) = (esc(&connect::line(&connect::program(), Some(name))), esc(name));
    format!(
        "<section class=after><h2>Як підключити</h2><p>Claude Code, одна команда в терміналі:</p><pre>claude mcp add --scope user horoshop-{name} -- {line}</pre><p>Cursor, Codex та інші програми: <code>horoshop-mcp connect --agent {name}</code></p>
<details><summary>Видалити агента</summary><p>Програма, яка працює від імені «{name}», більше не відкриє магазин.</p><form method=post><input type=hidden name=remove value=1><button class=danger>Видалити «{name}»</button></form></details></section>"
    )
}

/// A block with tools. It is open when one of them has a rule of its own.
fn tools(r: &Rights, row: &str, list: &[&Op], first: impl Fn(&Op) -> &'static str) -> String {
    let open = if list.iter().any(|o| own(r, o).is_some()) { " open" } else { "" };
    let rows: String = list.iter().map(|o| tool(r, o, first(o))).collect();
    format!("<section><div class=row>{row}</div><details{open}><summary>Інструменти<span class=n></span></summary>{rows}</details></section>")
}

fn section(r: &Rights, s: Section, title: &str, about: &str) -> String {
    let now = Some(r.level(s)).filter(|l| *l != r.main());
    let row = format!(
        "<label for=s-{0}>{title}<small>{about}</small></label><select id=s-{0} name='s.{0}'>{1}</select>",
        s.name(),
        options(&levels(), Some("Як увесь магазин"), now)
    );
    let list: Vec<&Op> = ops::all().filter(|o| !is_shared(o) && o.always()[0] == s).collect();
    tools(r, &row, &list, |_| "Як розділ")
}

fn shared(r: &Rights) -> String {
    let row =
        "<span>Спільні інструменти<small>Працюють з усіма розділами й мають права того розділу, який чіпають. Тут їх можна тільки обмежити</small></span>";
    let list: Vec<&Op> = ops::all().filter(|o| is_shared(o)).collect();
    tools(r, row, &list, |o| if o.starts_others() || !o.works_with_any() { "Дозволено" } else { "Як розділ" })
}

/// The level that the page shows as the choice of a person for this tool.
fn own(r: &Rights, op: &Op) -> Option<Level> {
    // A level from a mask is not a choice for this tool: the mask has its own row.
    let level = r.tools().iter().find(|(n, _)| n == op.short()).map(|(_, l)| *l);
    // The own level of a shared tool only lowers. One that lowers nothing is the first choice.
    level.filter(|l| !is_shared(op) || !l.has(op.uses()))
}

fn tool(r: &Rights, op: &Op, first: &str) -> String {
    let (name, title) = (op.short(), uk::title(op.short()));
    let (key, word) = state_of(r.state(op));
    let now = own(r, op);
    let choices = options(&choices(op, now), Some(first), now);
    format!(
        "<div class=tool id='x-{name}'><span>{title}<small>{name}</small></span><i class={key}>{word}</i><select name='t.{name}' aria-label='{}'>{choices}</select></div>",
        esc(title)
    )
}

/// The exceptions for many tools at once. A person writes them in a terminal.
fn masks(r: &Rights) -> String {
    let one = |(name, level): &(String, Level)| {
        let (name, levels) = (esc(name), options(&levels(), Some("Прибрати правило"), Some(*level)));
        format!("<div class=tool><span><code>{name}</code></span><i></i><select name='t.{name}' aria-label='{name}'>{levels}</select></div>")
    };
    let rows: String = r.tools().iter().filter(|(n, _)| n.contains('*')).map(one).collect();
    if rows.is_empty() {
        return rows;
    }
    format!("<section><div class=row><span>Правила за назвою<small>Одне правило для кількох інструментів</small></span></div>{rows}</section>")
}

/// A few words about a rule for the menu.
fn short(r: &Rights) -> &'static str {
    match r.is_plain() {
        true => LEVELS.iter().find(|(l, ..)| *l == r.main()).map_or("", |(_, title, _)| title),
        false if r.main() == Level::OFF => "Тільки вибране",
        false => "З винятками",
    }
}

const STYLE: &str = include_str!("rules_page.css.html");
const SCRIPT: &str = include_str!("rules_page.js.html");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::tests::{page, send};

    /// A page that works with its own files, and what a browser does with it.
    struct Visit {
        port: u16,
        path: String,
        dir: PathBuf,
    }

    impl Visit {
        async fn new(name: &str, agents: &str) -> Visit {
            let dir = std::env::temp_dir().join(format!("horoshop-mcp-page-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("agents.json"), agents).unwrap();
            std::fs::write(dir.join("stores.json"), r#"{"a":{"baseUrl":"a.ua","password":"secret-1"},"b":{"baseUrl":"b.ua"}}"#).unwrap();
            let (page, files) = (page().await, Files { agents: dir.join("agents.json"), stores: dir.join("stores.json") });
            let (port, path) = page.place();
            tokio::spawn(async move {
                loop {
                    answer(page.next().await, &files).await;
                }
            });
            Visit { port, path, dir }
        }

        async fn get(&self, query: &str) -> String {
            self.post(query, "").await
        }

        async fn post(&self, query: &str, form: &str) -> String {
            send(self.port, &format!("127.0.0.1:{}", self.port), &format!("{}?{query}", self.path), form).await
        }

        fn agents(&self) -> Vec<Agent> {
            agents::all(&self.dir.join("agents.json")).unwrap()
        }

        fn rule(&self, name: &str) -> String {
            self.agents().iter().find(|a| a.name == name).map(|a| a.access.to_string()).unwrap_or_default()
        }
    }

    /// What the form of this page sends when a person changes nothing.
    fn form_of(html: &str) -> String {
        let select = |s: &str| {
            let name = s.split_once("name=")?.1.split(['>', ' ']).next()?.trim_matches('\'').to_string();
            let chosen = s.split("<option ").find(|o| o.contains(" selected>"))?.split_once("value=")?.1.split([' ', '>']).next()?.trim_matches('\'');
            Some(format!("{}={chosen}", query_encode(&name)))
        };
        html.split("<select ").skip(1).filter_map(|s| select(s.split("</select>").next()?)).collect::<Vec<_>>().join("&")
    }

    #[tokio::test]
    async fn a_person_makes_an_agent_changes_it_and_removes_it() {
        let v = Visit::new("make", r#"{"other":"write"}"#).await;
        let made = v.post("new=1", "name=bot&main=full&s.orders=read&s.design=&t.admin_banner_create=off&t.orders_get=").await;
        assert!(made.starts_with("HTTP/1.1 303") && made.contains("Location: ?agent=bot&done=made\r\n"), "{made}");
        assert_eq!(v.rule("bot"), "full,orders:read,admin_banner_create:off");
        let page = v.get("agent=bot&done=made").await;
        assert!(page.contains("Агента створено") && page.contains("--agent bot"));

        assert!(v.post("agent=bot&done=made", "main=read").await.contains("?agent=bot&done=saved\r\n"));
        assert_eq!((v.rule("bot").as_str(), v.rule("other").as_str()), ("read", "write"));
        assert!(v.post("agent=bot", "remove=1").await.contains("?new=1&done=removed\r\n"));
        assert_eq!(v.agents().len(), 1);
    }

    #[tokio::test]
    async fn a_look_and_a_save_change_no_right() {
        for rule in [
            "read",
            "full,orders:read",
            "off,products:write,customers:write-only",
            "read,orders:write,settings:off,admin_order_delete:off",
            "write,admin_order_update:write-only,admin_banner_create:read",
            "off,admin_blog_*:write,*_delete:off",
            "full,batch:read,admin_record_delete:read,call_api:off,list_stores:off",
            "read,products:write,admin_record_save:write",
            "full,call_api:write,batch:write-only,catalog_import:write",
        ] {
            let v = Visit::new("same", &json!({ "bot": rule }).to_string()).await;
            let saved = v.post("agent=bot", &form_of(&v.get("agent=bot").await)).await;
            assert!(saved.starts_with("HTTP/1.1 303"), "{rule}: {saved}");
            let (was, now) = (Rights::parse(rule).unwrap(), v.agents()[0].access.clone());
            assert!(now.within(&was) && was.within(&now) && states(&now)["tools"] == states(&was)["tools"], "{rule} → {now}");
        }
    }

    #[tokio::test]
    async fn the_page_asks_what_a_choice_changes_and_saves_nothing() {
        let v = Visit::new("check", r#"{"bot":"full"}"#).await;
        let answer = v.post("agent=bot", "check=1&main=full&s.orders=read&t.admin_banner_create=off").await;
        let json: Value = serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(json["rule"], "full,orders:read,admin_banner_create:off");
        let tools = &json["tools"];
        assert_eq!((&tools["admin_order_update"], &tools["orders_get"], &tools["admin_banner_create"]), (&json!("plan"), &json!("works"), &json!("closed")));
        assert_eq!(tools.as_object().unwrap().len(), ops::all().count());
        assert_eq!(v.rule("bot"), "full");
    }

    #[tokio::test]
    async fn one_store_can_have_another_rule_and_lose_it() {
        let v = Visit::new("store", r#"{"bot":"write,orders:read"}"#).await;
        assert!(v.get("agent=bot&store=a").await.contains("<option value='' selected>Як в інших магазинах</option>"));
        v.post("agent=bot&store=a", "main=read&s.orders=off").await;
        assert_eq!(v.agents()[0].rights("a").to_string(), "read,orders:off");
        assert_eq!(v.agents()[0].rights("b").to_string(), "write,orders:read");
        let common = v.post("agent=bot&store=a", "check=1&main=").await;
        assert!(common.contains("write,orders:read"), "{common}");
        v.post("agent=bot&store=a", "main=").await;
        assert!(v.agents()[0].stores.is_empty());
    }

    #[tokio::test]
    async fn the_limit_of_a_store_is_on_the_page_of_every_agent() {
        let v = Visit::new("limit", r#"{"bot":"full"}"#).await;
        assert!(!v.get("agent=bot").await.contains("має межу"));
        assert!(v.post("store=a", "main=write&s.customers=off").await.contains("?store=a&done=saved\r\n"));
        let page = v.get("agent=bot").await;
        assert!(page.contains("Магазин «a» має межу для всіх ШІ: <code>write,customers:off</code>") && !page.contains("Магазин «b»"));
        let file = std::fs::read_to_string(v.dir.join("stores.json")).unwrap();
        assert!(file.contains("secret-1") && !page.contains("secret-1"), "the password stays in the file and never goes to the page");
    }

    #[tokio::test]
    async fn a_wrong_form_is_an_error_in_words_and_saves_nothing() {
        let v = Visit::new("wrong", r#"{"bot":"read"}"#).await;
        for (query, form, says) in [
            ("new=1", "name=my+bot&main=read", "без пробілів"),
            ("new=1", "name=&main=read", "без пробілів"),
            ("new=1", "name=bot&main=full", "уже є"),
            ("store=a", "remove=1", "лише агента"),
        ] {
            let page = v.post(query, form).await;
            assert!(page.starts_with("HTTP/1.1 200") && page.contains("role=alert") && page.contains(says), "{form}: {page}");
        }
        assert!(v.post("new=1", "name=my+bot&main=full").await.contains("value='my bot'"), "the text of a person stays in the form");
        assert_eq!((v.agents().len(), v.rule("bot").as_str()), (1, "read"));
        std::fs::write(v.dir.join("agents.json"), "{\"bot\":").unwrap();
        assert!(v.get("agent=bot").await.contains("role=alert"), "a broken file is not an empty list");
    }

    #[tokio::test]
    async fn a_name_from_a_file_is_only_text() {
        let v = Visit::new("text", r#"{"x'><script>1</script>":"read"}"#).await;
        let page = v.get("").await;
        assert!(page.contains("Агент «x&#39;&gt;&lt;script&gt;1&lt;/script&gt;»") && page.matches("<script").count() == 1, "only the script of the page");
    }
}
