//! Redirects: old addresses that lead to pages of the store with a 301.

use super::{Ctx, Op};
use crate::admin::urls::{Address, Visit, as_path, key, loose};
use crate::error::{Error, Kind, Result, bad_args, needs_confirm, not_found, unexpected};
use crate::op;
use crate::schema::{Args, DRY, Param, T, opt, req, text_of};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const GROUP: &str = "seo";
/// Rows of a long answer.
const SHOWN: usize = 100;
const WRITES_AT_ONCE: usize = 4;
const BULK_LIMIT: usize = 10_000;
const FILE_LIMIT: u64 = 5_000_000;

/// The sections of the address table, by a word and by the number of the panel.
const SECTIONS: &[(&str, &str)] = &[("pages", "4"), ("products", "17"), ("blog", "172"), ("brands", "349"), ("filter_presets", "364"), ("files", "425")];

const TO: Param = opt("to", T::Str, "Address of the page it leads to");
const HANDLER: Param = opt("handler", T::Id, "Instead of `to`, with record: pages (also categories), products, blog, brands, filter_presets");
const RECORD: Param = opt("record", T::Id, "Id of the page, product…");
const FORCE: Param = opt("force", T::Bool, "true: write in spite of a conflict");
const PAIR: &[Param] = &[req("from", T::Str, "The old address"), TO, HANDLER, RECORD];

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_redirect_list", "List redirects",
        "The 301 redirects: id, old address, new address. `problems` names loops, doubles and redirects that hide a live page. Redirects that only add the last slash are counted, slashes:true lists them.",
        "редіректи редиректы 301 перенаправлення перенаправления старі посилання старые ссылки",
        [
            opt("search", T::Str, "A part of the old address, the new address or the title"), opt("slashes", T::Bool, "Also /page → /page/"),
            opt("includeTargets", T::Bool, "Also every address of the store with its handler and record"),
            opt("offset", T::Int, ""), opt("limit", T::Int, "Default 100"),
        ], list),
    op!(Write "horoshop_admin_redirect_create", "Create a redirect",
        "An old address leads to a page of this store with a 301. The whole address counts: /old and /old/ are two redirects, a query too. Capital letters do not matter. Refuses an address that a live page or another redirect has.",
        "редірект редирект 301 створити создать перенаправлення старе посилання стара адреса старого адреса",
        [req("uri", T::Str, "The old address"), TO, HANDLER, RECORD, FORCE, DRY], create),
    op!(Write "horoshop_admin_redirect_update", "Change a redirect",
        "Changes the old address or the target of a redirect. A new target gives a new id.",
        "змінити редірект изменить редирект",
        [req("id", T::Id, "From horoshop_admin_redirect_list"), opt("from", T::Str, "New old address"), TO, HANDLER, RECORD, FORCE, DRY], update),
    op!(Write "horoshop_admin_redirect_bulk_create", "Create many redirects",
        "Creates redirects from a list or a file, for example after a move from another platform. The dry run names every conflict. A conflict stops the whole call unless skipConflicts or force.",
        "масово редіректи массово редиректы переїзд перенос магазину csv",
        [
            opt("redirects", T::List(&T::Obj(PAIR)), "The pairs"), opt("csvFile", T::Str, "Absolute path: old,new in each line; comma, semicolon or tab"),
            opt("payloadFile", T::Str, "Absolute path of JSON {\"redirects\":[…]}"),
            opt("skipConflicts", T::Bool, "Create the clean ones, skip the rest"), FORCE, DRY,
        ], bulk),
    op!(Write "horoshop_admin_redirect_generate_slashes", "Redirects for the last slash",
        "The generator of the panel for whole sections: type 2 makes /page → /page/ (the usual one, without it /page gives 404), type 1 the other way. It can give existing redirects a new id. The answer shows the difference.",
        "слеш слэш генератор редіректів редиректов",
        [
            req("handlers", T::List(&T::Id), "pages, products, blog, brands, filter_presets, files"), req("type", T::IntEnum(&[1, 2]), "2: /page → /page/. 1: /page/ → /page"),
            opt("keepEmpty", T::Bool, "Keep the rows with an empty address that it leaves"), DRY,
        ], slashes),
    op!(Destructive "horoshop_admin_redirect_delete", "Delete redirects", "The old addresses give 404 after that.",
        "видалити редірект удалить редирект", [opt("id", T::Id, "Redirect id"), opt("ids", T::List(&T::Id), "Several ids"), DRY], delete),
];

fn section(name: &str) -> Result<String> {
    let n = name.trim().to_lowercase();
    if n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() {
        return Ok(n);
    }
    let n = match n.as_str() {
        "page" | "category" | "categories" => "pages",
        "product" => "products",
        "news" | "blog_posts" | "blog_post" => "blog",
        "brand" => "brands",
        "filter_preset" => "filter_presets",
        "file" => "files",
        other => other,
    };
    SECTIONS
        .iter()
        .find(|(word, _)| *word == n)
        .map(|(_, id)| id.to_string())
        .ok_or_else(|| bad_args(format!("There is no section «{name}»")).hint(format!("Sections: {}", SECTIONS.map_words())))
}

trait Words {
    fn map_words(&self) -> String;
}

impl Words for [(&str, &str)] {
    fn map_words(&self) -> String {
        self.iter().map(|(w, id)| format!("{w} ({id})")).collect::<Vec<_>>().join(", ")
    }
}

/// `/page` → `/page/` and back.
fn only_slash(from: &str, to: &str) -> bool {
    key(from) != key(to) && loose(from) == loose(to)
}

/// All addresses by the exact text, and all old addresses with the pages they lead to.
struct Map<'a> {
    live: HashMap<String, &'a Address>,
    loose: HashMap<String, &'a Address>,
    old: HashMap<String, Vec<&'a Address>>,
}

impl<'a> Map<'a> {
    fn new(all: &'a [Address]) -> Self {
        let mut m = Map { live: HashMap::new(), loose: HashMap::new(), old: HashMap::new() };
        for a in all {
            m.live.insert(key(&a.url), a);
            m.loose.insert(loose(&a.url), a);
            for o in &a.old {
                m.old.entry(key(&o.from)).or_default().push(a);
            }
        }
        m
    }

    fn page(&self, path: &str) -> Option<&'a Address> {
        self.live.get(&key(path)).or_else(|| self.loose.get(&loose(path))).copied()
    }

    /// True when a visitor of this address comes back to it.
    fn loops(&self, start: &str) -> bool {
        let (mut at, mut seen) = (key(start), HashSet::new());
        while let Some(next) = self.old.get(&at).and_then(|l| l.first()) {
            at = key(&next.url);
            if at == key(start) {
                return true;
            }
            if !seen.insert(at.clone()) {
                return false;
            }
        }
        false
    }

    /// True when this redirect is there.
    fn leads(&self, from: &str, to: &Address) -> bool {
        self.old.get(&key(from)).is_some_and(|l| l.iter().any(|x| x.url == to.url))
    }

    /// Why a new redirect is wrong. None: it is fine.
    fn conflict(&self, from: &str, to: &Address) -> Option<String> {
        if key(from) == key(&to.url) {
            return Some("it leads to itself".into());
        }
        if let Some(a) = self.old.get(&key(from)).and_then(|l| l.first()) {
            return Some(format!("it leads to {} already", a.url));
        }
        let mut at = key(&to.url);
        for _ in 0..20 {
            let Some(next) = self.old.get(&at).and_then(|l| l.first()) else { break };
            at = key(&next.url);
            if at == key(from) {
                return Some(format!("a loop: {} leads back to it", to.url));
            }
        }
        self.live.get(&key(from)).map(|a| format!("a live page has this address: «{}»", a.title))
    }
}

fn row(a: &Address, id: &str, from: &str) -> Value {
    json!({ "id": id, "from": from, "to": a.url, "title": a.title })
}

fn problems(all: &[Address], map: &Map) -> Vec<Value> {
    let mut out = Vec::new();
    for a in all {
        for o in &a.old {
            let k = key(&o.from);
            let why = if k == key(&a.url) {
                "leads to itself: the page does not open".to_string()
            } else if map.loops(&o.from) {
                "a loop: the page does not open".into()
            } else if map.old.get(&k).is_some_and(|l| l.iter().any(|x| x.url != a.url)) {
                "two redirects have this old address".into()
            } else if let Some(p) = map.live.get(&k) {
                format!("hides the live page «{}»", p.title)
            } else if !o.from.starts_with('/') {
                "does not work: the address has no first slash".into()
            } else if o.from.contains('%') && crate::net::body::percent_decode(&o.from) != o.from {
                "does not work: the store compares decoded letters, not %D0%B0".into()
            } else {
                continue;
            };
            out.push(json!({ "id": o.id, "from": o.from, "to": a.url, "why": why }));
        }
    }
    out
}

async fn list(c: &Ctx, a: &Args) -> Result<Value> {
    let all = c.admin().addresses(false).await?;
    let map = Map::new(&all);
    let part = a.str("search").map(str::to_lowercase);
    let hit = |texts: [&str; 3]| part.as_ref().is_none_or(|p| texts.iter().any(|t| t.to_lowercase().contains(p.as_str())));
    let (mut rows, mut slash) = (Vec::new(), 0usize);
    for x in &all {
        for o in &x.old {
            if only_slash(&o.from, &x.url) && !a.flag("slashes") {
                slash += 1;
            } else if hit([&o.from, &x.url, &x.title]) {
                rows.push(row(x, &o.id, &o.from));
            }
        }
    }
    let (offset, limit) = (a.int("offset").unwrap_or(0).max(0) as usize, a.int("limit").unwrap_or(SHOWN as i64).max(0) as usize);
    let mut out = json!({ "total": rows.len(), "redirects": rows.iter().skip(offset).take(limit).collect::<Vec<_>>() });
    if slash > 0 {
        out["slashRedirects"] = json!(slash);
    }
    let bad = problems(&all, &map);
    if !bad.is_empty() {
        out["problemCount"] = json!(bad.len());
        out["problems"] = json!(bad.iter().take(SHOWN).collect::<Vec<_>>());
    }
    if a.flag("includeTargets") {
        let targets: Vec<Value> = all
            .iter()
            .filter(|x| hit([&x.url, &x.title, ""]))
            .map(|x| json!({ "url": x.url, "title": x.title, "section": x.section, "handler": x.handler, "record": x.record }))
            .collect();
        out["addressCount"] = json!(targets.len());
        out["addresses"] = json!(targets.iter().skip(offset).take(limit).collect::<Vec<_>>());
    }
    Ok(out)
}

/// The page that a redirect leads to.
async fn target(c: &Ctx, to: Option<&str>, handler: Option<&str>, record: Option<&str>) -> Result<Address> {
    match (to, handler, record) {
        (Some(to), None, None) => {
            let path = as_path(c.store().http.base(), to)?;
            let near = c.admin().addresses_like(&path).await?;
            if let Some(a) = Map::new(&near).page(&path) {
                return Ok(a.clone());
            }
            let few: Vec<&str> = near.iter().take(8).map(|a| a.url.as_str()).collect();
            Err(not_found(format!("The store has no page with the address «{path}»")).hint(if few.is_empty() {
                "Find it with horoshop_admin_redirect_list includeTargets:true and search".to_string()
            } else {
                format!("Similar addresses: {}", few.join(", "))
            }))
        }
        (None, Some(h), Some(r)) => {
            let h = section(h)?;
            let all = c.admin().addresses(false).await?;
            all.into_iter().find(|a| a.handler == h && a.record == r).ok_or_else(|| not_found(format!("The section {h} has no record {r} with an address")))
        }
        _ => Err(bad_args("Pass `to`, or `handler` with `record`")),
    }
}

/// What stands at an old address before a write.
#[derive(Debug, PartialEq)]
enum State {
    Free,
    /// It leads to the wanted page already.
    Same,
    Blocked(String),
}

/// From what a visitor gets now.
fn seen(from: &str, to: &Address, now: &Visit, there: &Visit) -> State {
    if key(from) == key(&to.url) {
        return State::Blocked(format!("«{from}» is the address of the page itself"));
    }
    if let Some(next) = &now.to {
        return if key(next) == key(&to.url) { State::Same } else { State::Blocked(format!("«{from}» leads to «{next}» already")) };
    }
    if now.live() {
        return State::Blocked(format!("A live page answers at «{from}», the redirect would hide it"));
    }
    match &there.to {
        Some(next) if key(next) == key(from) => State::Blocked(format!("A loop: «{}» leads to «{from}»", to.url)),
        Some(next) => State::Blocked(format!("The target «{}» leads on to «{next}»", to.url)),
        None => State::Free,
    }
}

/// Asks the storefront: two requests. When it wants a browser, the table of addresses answers.
async fn state(c: &Ctx, from: &str, to: &Address) -> Result<State> {
    let (now, there) = tokio::try_join!(c.admin().visit(from), c.admin().visit(&to.url))?;
    if let (Some(now), Some(there)) = (now, there) {
        return Ok(seen(from, to, &now, &there));
    }
    let all = c.admin().addresses(true).await?;
    let map = Map::new(&all);
    Ok(match map.conflict(from, to) {
        _ if map.leads(from, to) => State::Same,
        Some(why) => State::Blocked(format!("«{from}»: {why}")),
        None => State::Free,
    })
}

/// Checks that the old address works: on the storefront, or in the table.
async fn proof(c: &Ctx, from: &str, to: &Address) -> Result<&'static str> {
    let got = match c.admin().visit(from).await? {
        Some(v) if v.to.as_deref().is_some_and(|t| key(t) == key(&to.url)) => return Ok("the old address opens the page"),
        Some(v) => v.to.map_or(format!("HTTP {}", v.status), |t| format!("«{t}»")),
        None if c.admin().has_redirect(from, to).await? => return Ok("the table of the panel has it"),
        None => "nothing in the table of the panel".into(),
    };
    Err(Error::new(Kind::NotSaved, format!("The store took the redirect, but «{from}» gives {got} and not «{}»", to.url))
        .hint("horoshop_admin_redirect_list shows what the store has"))
}

async fn create(c: &Ctx, a: &Args) -> Result<Value> {
    let from = as_path(c.store().http.base(), a.need("uri")?)?;
    let to = target(c, a.str("to"), a.str("handler"), a.str("record")).await?;
    let mut out = json!({ "from": from, "to": to.url, "title": to.title });
    let why = match state(c, &from, &to).await? {
        State::Same => {
            out["alreadyThere"] = json!(true);
            return Ok(out);
        }
        State::Blocked(w) => Some(w),
        State::Free => None,
    };
    if a.dry() {
        out["dryRun"] = json!(true);
        if let Some(w) = why {
            out["blocked"] = json!([w]);
        }
        return Ok(out);
    }
    if let Some(w) = why.filter(|_| !a.flag("force")) {
        return Err(needs_confirm(w).hint("Pass force:true to write it anyway"));
    }
    out["id"] = json!(c.admin().redirect_add(&from, &to).await?);
    out["checked"] = json!(proof(c, &from, &to).await?);
    out["saved"] = json!(true);
    Ok(out)
}

/// The page and the old address of a redirect.
fn by_id(all: &[Address], id: &str) -> Option<(Address, String)> {
    all.iter().find_map(|a| a.old.iter().find(|o| o.id == id).map(|o| (a.clone(), o.from.clone())))
}

async fn find(c: &Ctx, id: &str) -> Result<(Address, String)> {
    if let Some(x) = by_id(&c.admin().addresses(false).await?, id) {
        return Ok(x);
    }
    by_id(&c.admin().addresses(true).await?, id)
        .ok_or_else(|| not_found(format!("There is no redirect {id}")).hint("horoshop_admin_redirect_list shows the ids"))
}

async fn update(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("id")?;
    let (page, was) = find(c, id).await?;
    let from = a.str("from").map(|f| as_path(c.store().http.base(), f)).transpose()?.unwrap_or_else(|| was.clone());
    let to = if a.str("to").is_some() || a.str("record").is_some() { target(c, a.str("to"), a.str("handler"), a.str("record")).await? } else { page.clone() };
    let mut changes = Vec::new();
    if from != was {
        changes.push(json!({ "field": "from", "from": was, "to": from }));
    }
    let moved = to.url != page.url;
    if moved {
        changes.push(json!({ "field": "to", "from": page.url, "to": to.url }));
    }
    let mut out = json!({ "id": id, "changes": changes });
    if changes.is_empty() {
        return Ok(out);
    }
    // The old address of this redirect itself is not a conflict.
    let why = match state(c, &from, &to).await? {
        State::Blocked(w) if key(&from) != key(&was) || key(&from) == key(&to.url) => Some(w),
        State::Same if key(&from) != key(&was) => Some(format!("Another redirect leads from «{from}» to the same page")),
        _ => None,
    };
    if a.dry() {
        out["dryRun"] = json!(true);
        if let Some(w) = why {
            out["blocked"] = json!([w]);
        }
        return Ok(out);
    }
    if let Some(w) = why.filter(|_| !a.flag("force")) {
        return Err(needs_confirm(w).hint("Pass force:true to write it anyway"));
    }
    if moved {
        // The panel ignores a new target of an existing redirect. The new one comes
        // first: a failure in between leaves the old one in its place.
        let new = c.admin().redirect_add(&from, &to).await?;
        c.admin().redirect_remove(id).await?;
        out["id"] = json!(new);
        out["previousId"] = json!(id);
    } else {
        c.admin().redirect_move(id, &from).await?;
    }
    out["checked"] = json!(proof(c, &from, &to).await?);
    out["saved"] = json!(true);
    Ok(out)
}

async fn delete(c: &Ctx, a: &Args) -> Result<Value> {
    let mut ids = a.strs("ids");
    ids.extend(a.str("id").map(String::from));
    if ids.is_empty() {
        return Err(bad_args("Pass id or ids"));
    }
    let mut all = c.admin().addresses(false).await?;
    if ids.iter().any(|i| by_id(&all, i).is_none()) {
        all = c.admin().addresses(true).await?;
    }
    let (mut found, mut gone) = (Vec::new(), Vec::new());
    for id in &ids {
        match by_id(&all, id) {
            Some((page, from)) => found.push((id.clone(), from, page)),
            None => gone.push(id.clone()),
        }
    }
    let rows: Vec<Value> = found.iter().take(SHOWN).map(|(id, from, page)| row(page, id, from)).collect();
    let mut out = json!({ "total": found.len(), "redirects": rows });
    if !gone.is_empty() {
        out["notFound"] = json!(gone);
    }
    if found.is_empty() {
        out["alreadyGone"] = json!(true);
        return Ok(out);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    let jobs: Vec<_> = found.iter().map(|(id, ..)| c.admin().redirect_remove(id)).collect();
    let done: Vec<Result<()>> = futures_util::stream::iter(jobs).buffered(WRITES_AT_ONCE).collect().await;
    let failed: Vec<Value> = found.iter().zip(&done).filter_map(|((id, ..), r)| r.as_ref().err().map(|e| json!({ "id": id, "why": e.message }))).collect();
    let after = c.admin().addresses(true).await?;
    let left: Vec<&str> = found.iter().filter(|(id, ..)| by_id(&after, id).is_some()).map(|(id, ..)| id.as_str()).collect();
    if !left.is_empty() {
        return Err(
            Error::new(Kind::NotSaved, format!("The store still has {} of {} redirects: {}", left.len(), found.len(), left.join(", "))).details(json!(failed))
        );
    }
    out["deleted"] = json!(found.len());
    Ok(out)
}

/// One wish of a bulk call: the old address and the page, or why there is no page.
struct Wish {
    from: String,
    to: Result<Address>,
}

/// `old,new` in each line. A line that starts with # and a header are skipped.
fn read_csv(text: &str) -> Result<Vec<(String, String)>> {
    let text = text.trim_start_matches('\u{feff}');
    let line = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("");
    let by = ['\t', ';', ','].into_iter().find(|d| line.contains(*d)).ok_or_else(|| bad_args("The file has no pairs: each line is «old,new»"))?;
    let clean = |s: &str| s.trim().trim_matches('"').trim().to_string();
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.trim().starts_with('#')) {
        let mut cells = line.split(by).map(clean);
        let (from, to) = (cells.next().unwrap_or_default(), cells.next().unwrap_or_default());
        // A header has words, an address has a slash or a dot.
        if out.is_empty() && !from.contains(['/', '.']) && !to.contains(['/', '.']) {
            continue;
        }
        if from.is_empty() || to.is_empty() {
            return Err(bad_args(format!("Line {} has no pair: «{}»", n + 1, line.trim())));
        }
        out.push((from, to));
    }
    Ok(out)
}

fn read_file(path: &str) -> Result<String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return Err(bad_args(format!("«{path}» is not an absolute path")));
    }
    let wrong = |e: std::io::Error| bad_args(format!("Cannot read {path}: {e}"));
    let size = std::fs::metadata(p).map_err(wrong)?.len();
    if size > FILE_LIMIT {
        return Err(bad_args(format!("{path} has {size} bytes, the limit is {FILE_LIMIT}")));
    }
    std::fs::read_to_string(p).map_err(wrong)
}

/// The pairs of the call, from one of its three sources.
fn pairs(a: &Args) -> Result<Vec<Value>> {
    let list = match (a.list("redirects"), a.str("csvFile"), a.str("payloadFile")) {
        (l, None, None) if !l.is_empty() => l.to_vec(),
        ([], Some(f), None) => read_csv(&read_file(f)?)?.into_iter().map(|(from, to)| json!({ "from": from, "to": to })).collect(),
        ([], None, Some(f)) => {
            let v: Value = serde_json::from_str(&read_file(f)?).map_err(|e| bad_args(format!("{f} is not JSON: {e}")))?;
            v["redirects"].as_array().or(v.as_array()).cloned().ok_or_else(|| bad_args(format!("{f} has no list «redirects»")))?
        }
        _ => return Err(bad_args("Pass redirects, csvFile or payloadFile, one of them")),
    };
    if list.is_empty() || list.len() > BULK_LIMIT {
        return Err(bad_args(format!("{} redirects. The limit is 1–{BULK_LIMIT}", list.len())));
    }
    Ok(list)
}

fn wish(base: &str, map: &Map, all: &[Address], v: &Value) -> Result<Wish> {
    let from = as_path(base, &text_of(&v["from"]))?;
    let text = |k: &str| Some(text_of(&v[k])).filter(|t| !t.is_empty());
    let to = match (text("to"), text("handler"), text("record")) {
        (Some(to), ..) => as_path(base, &to).and_then(|p| map.page(&p).cloned().ok_or_else(|| not_found(format!("the store has no page «{p}»")))),
        (None, Some(h), Some(r)) => section(&h)
            .and_then(|h| all.iter().find(|a| a.handler == h && a.record == r).cloned().ok_or_else(|| not_found(format!("the section {h} has no record {r}")))),
        _ => Err(bad_args("no `to` and no `handler` with `record`")),
    };
    Ok(Wish { from, to })
}

async fn bulk(c: &Ctx, a: &Args) -> Result<Value> {
    let list = pairs(a)?;
    let all = c.admin().addresses(true).await?;
    let map = Map::new(&all);
    let base = c.store().http.base();
    let (mut clean, mut conflicts, mut already, mut seen) = (Vec::new(), Vec::new(), 0usize, HashSet::new());
    for (n, v) in list.iter().enumerate() {
        let bad = |why: String| json!({ "row": n + 1, "from": v["from"], "to": v["to"], "why": why });
        let w = match wish(base, &map, &all, v) {
            Ok(w) => w,
            Err(e) => {
                conflicts.push(bad(e.message));
                continue;
            }
        };
        let to = match w.to {
            Ok(to) => to,
            Err(e) => {
                conflicts.push(bad(e.message));
                continue;
            }
        };
        if map.leads(&w.from, &to) {
            already += 1;
        } else if !seen.insert(key(&w.from)) {
            conflicts.push(bad("the list has this old address two times".into()));
        } else if let Some(why) = map.conflict(&w.from, &to).filter(|_| !a.flag("force")) {
            conflicts.push(bad(why));
        } else {
            clean.push((w.from, to));
        }
    }
    let sample = |l: &[(String, Address)]| json!(l.iter().take(20).map(|(f, t)| json!({ "from": f, "to": t.url })).collect::<Vec<_>>());
    let mut out = json!({ "given": list.len(), "alreadyThere": already });
    if !conflicts.is_empty() {
        out["conflictCount"] = json!(conflicts.len());
        out["conflicts"] = json!(conflicts.iter().take(SHOWN).collect::<Vec<_>>());
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        out["willCreate"] = json!(clean.len());
        out["sample"] = sample(&clean);
        return Ok(out);
    }
    if !conflicts.is_empty() && !a.flag("skipConflicts") {
        return Err(needs_confirm(format!("{} of {} redirects have a conflict, nothing is written", conflicts.len(), list.len()))
            .hint("Fix them, or pass skipConflicts:true to create the rest")
            .details(out));
    }
    let jobs: Vec<_> = clean.iter().map(|(f, t)| c.admin().redirect_add(f, t)).collect();
    let done: Vec<Result<Option<String>>> = futures_util::stream::iter(jobs).buffered(WRITES_AT_ONCE).collect().await;
    let failed: Vec<Value> = clean.iter().zip(&done).filter_map(|((f, _), r)| r.as_ref().err().map(|e| json!({ "from": f, "why": e.message }))).collect();
    let after = c.admin().addresses(true).await?;
    let now = Map::new(&after);
    let missing: Vec<&str> = clean.iter().filter(|(f, t)| !now.leads(f, t)).map(|(f, _)| f.as_str()).collect();
    out["created"] = json!(clean.len() - missing.len());
    out["sample"] = sample(&clean);
    out["saved"] = json!(missing.is_empty());
    if !missing.is_empty() {
        out["notCreated"] = json!(missing.iter().take(SHOWN).collect::<Vec<_>>());
        out["errors"] = json!(failed.iter().take(20).collect::<Vec<_>>());
    }
    Ok(out)
}

/// Every redirect as (old address, target) → id.
fn pairs_of(all: &[Address]) -> HashMap<(String, String), String> {
    all.iter().flat_map(|a| a.old.iter().map(|o| ((o.from.clone(), a.url.clone()), o.id.clone()))).collect()
}

async fn slashes(c: &Ctx, a: &Args) -> Result<Value> {
    let sections: Vec<String> = a.strs("handlers").iter().map(|h| section(h)).collect::<Result<_>>()?;
    if sections.is_empty() {
        return Err(bad_args("handlers is empty").hint(format!("Sections: {}", SECTIONS.map_words())));
    }
    let kind = a.int("type").ok_or_else(|| bad_args("type is 1 or 2"))?;
    let before = c.admin().addresses(true).await?;
    let cover: Vec<Value> = sections
        .iter()
        .map(|s| {
            let of: Vec<&Address> = before.iter().filter(|x| x.handler == *s).collect();
            let have = of.iter().filter(|x| x.old.iter().any(|o| only_slash(&o.from, &x.url))).count();
            json!({ "handler": s, "section": of.first().map(|x| x.section.as_str()), "addresses": of.len(), "withSlashRedirect": have })
        })
        .collect();
    let mut out = json!({ "type": kind, "sections": cover });
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    c.admin().redirect_generate(&sections, &kind.to_string()).await?;
    let mut after = c.admin().addresses(true).await?;
    let empty: Vec<String> = after.iter().flat_map(|x| &x.old).filter(|o| o.from.trim().is_empty()).map(|o| o.id.clone()).collect();
    if !empty.is_empty() && !a.flag("keepEmpty") {
        for id in &empty {
            c.admin().redirect_remove(id).await?;
        }
        out["emptyRowsRemoved"] = json!(empty.len());
        after = c.admin().addresses(true).await?;
    }
    let (was, now) = (pairs_of(&before), pairs_of(&after));
    let added: Vec<Value> = now.keys().filter(|k| !was.contains_key(*k)).map(|(f, t)| json!({ "from": f, "to": t })).collect();
    let gone: Vec<Value> = was.keys().filter(|k| !now.contains_key(*k)).map(|(f, t)| json!({ "from": f, "to": t })).collect();
    out["added"] = json!(added.len());
    out["newId"] = json!(now.iter().filter(|(k, id)| was.get(*k).is_some_and(|w| w != *id)).count());
    out["sample"] = json!(added.iter().take(20).collect::<Vec<_>>());
    if !gone.is_empty() {
        out["removed"] = json!(gone);
    }
    if added.is_empty() && gone.is_empty() && now.is_empty() {
        return Err(unexpected("The store has no redirects after the generator"));
    }
    out["saved"] = json!(true);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::urls::Old;

    fn page(record: &str, url: &str, old: &[&str]) -> Address {
        let old = old.iter().enumerate().map(|(n, f)| Old { id: format!("{record}{n}"), from: f.to_string() }).collect();
        Address { handler: "4".into(), record: record.into(), url: url.into(), section: "S".into(), title: format!("T{record}"), old }
    }

    #[test]
    fn conflicts_are_seen_before_a_write() {
        let all = [page("1", "/a/", &["/a", "/old", "/b/"]), page("2", "/b/", &[]), page("3", "/c/", &[])];
        let m = Map::new(&all);
        let why = |from: &str, to: usize| m.conflict(from, &all[to]);
        assert_eq!(why("/free", 0), None);
        assert!(why("/A/", 0).unwrap().contains("itself"));
        assert!(why("/OLD", 2).unwrap().contains("/a/ already"));
        assert!(why("/a/", 1).unwrap().contains("loop"), "{:?}", why("/a/", 1));
        assert!(why("/c/", 0).unwrap().contains("live page"));
        assert_eq!(m.page("/A").unwrap().record, "1");
    }

    #[test]
    fn problems_of_a_store_are_named() {
        let all = [page("1", "/a/", &["/b/", "/a", "x", "/%D0%B0"]), page("2", "/b/", &["/a/", "/x"]), page("3", "/c/", &["/x", "/d/"]), page("4", "/d/", &[])];
        let bad = problems(&all, &Map::new(&all));
        let why = |from: &str| bad.iter().find(|p| p["from"] == from).map(|p| p["why"].as_str().unwrap().to_string()).unwrap_or_default();
        assert!(why("/b/").contains("loop") && why("/a/").contains("loop"));
        assert!(why("x").contains("first slash") && why("/%D0%B0").contains("decoded"));
        assert!(why("/x").contains("two redirects") && why("/d/").contains("hides"));
        assert_eq!(why("/a"), "");
    }

    #[test]
    fn a_csv_of_any_kind_is_read() {
        let want = vec![("/a".to_string(), "/b/".to_string()), ("https://s.ua/c,d".to_string(), "/e/".to_string())];
        assert_eq!(read_csv("\u{feff}old;new\n# x\n/a;/b/\n\n\"https://s.ua/c,d\";/e/\n").unwrap(), want);
        assert_eq!(read_csv("/a\t/b/").unwrap(), [("/a".to_string(), "/b/".to_string())]);
        assert!(read_csv("/a,").is_err() && read_csv("just words").is_err());
    }

    #[test]
    fn a_visit_tells_what_blocks() {
        let to = page("1", "/a/", &[]);
        let v = |status, to: Option<&str>| Visit { status, to: to.map(String::from) };
        let why = |now: Visit, there: Visit| match seen("/x", &to, &now, &there) {
            State::Blocked(w) => w,
            other => format!("{other:?}"),
        };
        assert_eq!(why(v(404, None), v(200, None)), "Free");
        assert_eq!(why(v(301, Some("/A/")), v(200, None)), "Same");
        assert!(why(v(200, None), v(200, None)).contains("live page"));
        assert!(why(v(301, Some("/c/")), v(200, None)).contains("already"));
        assert!(why(v(404, None), v(301, Some("/x"))).contains("loop"));
        assert!(why(v(404, None), v(301, Some("/y"))).contains("leads on"));
    }

    #[test]
    fn a_section_has_a_word_and_a_number() {
        assert_eq!(section("Category").unwrap(), "4");
        assert_eq!(section("17").unwrap(), "17");
        assert!(section("x").is_err());
    }
}
