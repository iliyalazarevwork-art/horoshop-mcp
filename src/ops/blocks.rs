//! The blocks of the pages: what stands where on a computer and on a phone, and the places for banners.

use super::banners::{Place, places};
use super::options::{PAGES, block_name};
use super::search::fold;
use super::{Ctx, Op, design, gallery};
use crate::access::Section;
use crate::admin::banners::Banner;
use crate::admin::theme::{Change, at, at_mut, diff, to_write};
use crate::error::{Error, Result, bad_args, not_found, rejected};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use serde_json::{Map, Value, json};

const GROUP: &str = "design";
const DEVICES: [&str; 2] = ["computer", "phone"];
const HOME: &str = "homepage";
/// The part of the design with the places for banners.
const BANNERS: &str = "banners";
const PLACE: &str = "banner_line_";

const PAGE_WORDS: [&str; PAGES.len()] = {
    let mut out = [""; PAGES.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = PAGES[i].word;
        i += 1;
    }
    out
};

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_design_blocks", "Blocks of a page",
        "Which blocks stand on a page and in which order, on a computer and on a phone. on:false = hidden, unused = the design has it and the page does not show it. The settings of a block: horoshop_admin_design_options section=<settings>.<block>.",
        "блоки сторінки порядок склад головна шапка підвал картка товару блоки страницы порядок главная что стоит вкладки",
        [
            opt("page", T::Enum(&PAGE_WORDS), "Default home. menu is only on phones, footer only on computers"),
            opt("device", T::Enum(&DEVICES), "Default both"),
        ], blocks),
    op!(Write "horoshop_admin_design_block_move", "Move or hide a block",
        "Puts one block of a page before or after another one, or in another part of the page, and turns it on or off. On computers and phones together, if device does not say more. horoshop_admin_design_rollback takes it back.",
        "перемістити блок пересунути сховати показати вище нижче прибрати вкладку переставить блок скрыть убрать поднять опустить порядок",
        [
            req("block", T::Str, "Block from horoshop_admin_design_blocks: brands"), opt("page", T::Enum(&PAGE_WORDS), "Default home"),
            opt("before", T::Str, "Block that comes after it"), opt("after", T::Str, "Or the block over it"),
            opt("part", T::Str, "Or a part of the page, to its end: bottom_right"), opt("on", T::Bool, "false: buyers do not see it"),
            opt("device", T::Enum(&DEVICES), "Default both"), DRY,
        ], block_move),
    op!(Write "horoshop_admin_banner_place_set", "Make or change a place for banners",
        "A place on the home page where banners stand: how many in a row, the height, what is over it. Without section it makes a new place, then fill it with horoshop_admin_banner_create. A new form also changes the banners in it. horoshop_admin_design_rollback takes it back.",
        "місце для банерів новий ряд банерів слайдер два банери поруч висота банера место для баннеров ряд слайдер два баннера рядом высота",
        [
            opt("section", T::Str, "Place from horoshop_admin_banners. Leave it out to make a new one"),
            opt("form", T::Enum(&["block", "2x", "3x", "4x", "blockplus", "cover", "wideblock", "wide2x", "wide3x", "wide4x"]),
                "block: one picture, several change each other. 2x, 3x, 4x: so many side by side. blockplus: a big one and two small ones. cover, wide…: from edge to edge of the screen"),
            opt("size", T::Enum(&["s", "m", "l"]), "Height"), opt("gaps", T::Enum(&["0px", "8px", "16px", "24px"]), "Between the pictures"),
            opt("radius", T::Enum(&["0px", "2px", "4px", "8px"]), "Round corners"),
            opt("phoneLayout", T::Enum(&["default", "slider", "column", "2-column"]), "A row on a phone. default: as on a computer"),
            opt("before", T::Str, "Block of the home page that comes after it: brands. A new place goes to the top by default"), opt("after", T::Str, "Or the block over it"),
            opt("showOn", T::Enum(&["any", "computer", "phone"]), ""), opt("on", T::Bool, "false: buyers do not see it"),
            opt("remove", T::Bool, "true: the place goes away. Its banners stay in the panel, nobody sees them"), DRY,
        ], place_set)
        .touches(&[Section::Design, Section::Content]),
];

/// `homepage`, `mobile.homepage`
fn root(part: &str, device: &str) -> String {
    if device == "phone" { format!("mobile.{part}") } else { part.into() }
}

/// Where a block stands: the part of the page, the group in this part, the number in the list.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    part: usize,
    group: Option<usize>,
    at: usize,
}

/// A page of the design: its parts with their blocks.
#[derive(Debug, Clone, PartialEq)]
struct Layout {
    root: String,
    parts: Vec<(String, Vec<Value>)>,
}

/// `homepage.components.brands` is the block `brands`. A text of the store has the name of its field.
fn word_of(item: &Value) -> &str {
    let path = item["path"].as_str().and_then(|p| p.rsplit('.').next());
    path.or(item["content"]["field_name"].as_str()).unwrap_or("")
}

fn is_group(item: &Value) -> bool {
    item["blocks"].is_array()
}

/// The name that the panel shows. A place for banners has the title that a person gave it.
fn name_of(design: &Value, item: &Value) -> String {
    let own = item["path"].as_str().and_then(|p| at(design, p).ok()).unwrap_or(item);
    let kind = own["type"].as_str().unwrap_or("");
    let title = own["title"].as_str().or(item["title"].as_str()).unwrap_or("");
    match block_name(word_of(item), kind) {
        Some(n) if kind == "banner" && !title.is_empty() => format!("{n}: {title}"),
        Some(n) => n.into(),
        None => title.into(),
    }
}

/// What turns a block on: a setting of the design, a setting of the store, or the list of blocks itself.
#[derive(Debug, PartialEq)]
enum Switch {
    Design(String, bool),
    Store(String),
    Inside(bool),
}

fn switch(design: &Value, item: &Value) -> Switch {
    let (mut path, mut v) = match item["path"].as_str() {
        Some(p) => (format!("{p}.enabled"), at(design, p).map_or(&Value::Null, |b| &b["enabled"])),
        None => (String::new(), &item["enabled"]),
    };
    // A pointer leads to another setting. Two steps are enough: more would be a circle.
    for _ in 0..2 {
        if let Some(field) = v["field_name"].as_str() {
            return Switch::Store(field.into());
        }
        let Some(next) = v["path"].as_str() else { break };
        (path, v) = (next.into(), at(design, next).unwrap_or(&Value::Null));
    }
    let on = v.as_bool().unwrap_or(true);
    if path.is_empty() { Switch::Inside(on) } else { Switch::Design(path, on) }
}

impl Layout {
    fn of(design: &Value, root: &str) -> Option<Layout> {
        let sections = at(design, &format!("{root}.sections")).ok()?.as_object()?;
        let parts = sections.iter().map(|(name, s)| (name.clone(), s["blocks"].as_array().cloned().unwrap_or_default())).collect();
        Some(Layout { root: root.into(), parts })
    }

    fn list(&mut self, s: Spot) -> &mut Vec<Value> {
        let part = &mut self.parts[s.part].1;
        match s.group.and_then(|g| part[g]["blocks"].as_array().map(|_| g)) {
            Some(g) => part[g]["blocks"].as_array_mut().expect("a group has a list"),
            None => part,
        }
    }

    /// Every block with its place. The groups of a part are `right#1`, `right#2`.
    fn all(&self) -> Vec<(Spot, String, &Value)> {
        let mut out = Vec::new();
        for (part, (name, list)) in self.parts.iter().enumerate() {
            let mut groups = 0;
            for (n, item) in list.iter().enumerate() {
                if !is_group(item) {
                    out.push((Spot { part, group: None, at: n }, word_of(item).to_string(), item));
                    continue;
                }
                groups += 1;
                out.push((Spot { part, group: None, at: n }, format!("{name}#{groups}"), item));
                for (i, inner) in item["blocks"].as_array().into_iter().flatten().enumerate() {
                    out.push((Spot { part, group: Some(n), at: i }, word_of(inner).to_string(), inner));
                }
            }
        }
        out
    }

    /// A block by its word, by its path or by its name.
    fn find(&self, design: &Value, want: &str) -> Result<Spot> {
        let (want, all) = (want.trim(), self.all());
        if let Some((s, ..)) = all.iter().find(|(_, w, i)| w.eq_ignore_ascii_case(want) || i["path"].as_str() == Some(want)) {
            return Ok(*s);
        }
        let named: Vec<_> = all.iter().filter(|(_, _, i)| !is_group(i) && fold(&name_of(design, i)) == fold(want)).collect();
        match named.as_slice() {
            [(s, ..)] => Ok(*s),
            [] => Err(not_found(format!("«{}» has no block «{want}»", self.root)).hint(format!("It has: {}", self.words().join(", ")))),
            many => Err(bad_args(format!("Several blocks have the name «{want}»"))
                .hint(format!("Give one of: {}", many.iter().map(|(_, w, _)| w.as_str()).collect::<Vec<_>>().join(", ")))),
        }
    }

    fn words(&self) -> Vec<String> {
        self.all().into_iter().map(|(_, w, _)| w).collect()
    }

    /// The blocks that the design has for this page and that stand nowhere on it.
    fn unused(&self, design: &Value) -> Vec<String> {
        let on = self.words();
        let have = at(design, &format!("{}.components", self.root)).ok().and_then(Value::as_object);
        have.into_iter().flatten().filter(|(k, v)| v["type"].is_string() && !on.contains(k)).map(|(k, _)| k.clone()).collect()
    }

    fn show(&self, design: &Value) -> Value {
        let row = |word: &str, item: &Value| {
            let mut v = json!({ "block": word });
            let name = name_of(design, item);
            if !name.is_empty() {
                v["name"] = json!(name);
            }
            match switch(design, item) {
                Switch::Design(_, false) | Switch::Inside(false) => v["on"] = json!(false),
                Switch::Store(field) => v["on"] = json!(format!("setting {field} of the store")),
                _ => {}
            }
            v
        };
        let all = self.all();
        let part = |n: usize| -> Value {
            let own = all.iter().filter(|(s, ..)| s.part == n && s.group.is_none());
            own.map(|(s, word, item)| {
                if !is_group(item) {
                    return row(word, item);
                }
                let mut v = row(word, &json!({ "enabled": item["enabled"] }));
                if item["showTabs"] == json!(true) {
                    v["look"] = item["layout"].clone();
                }
                v["blocks"] = all.iter().filter(|(x, ..)| x.part == n && x.group == Some(s.at)).map(|(_, w, i)| row(w, i)).collect();
                v
            })
            .collect()
        };
        let parts: Map<String, Value> = self.parts.iter().enumerate().map(|(n, (name, _))| (name.clone(), part(n))).collect();
        let mut out = json!({ "settings": format!("{}.components", self.root), "parts": parts });
        let unused = self.unused(design);
        if !unused.is_empty() {
            out["unused"] = json!(unused);
        }
        out
    }

    /// Puts a block before or after another one, or to the end of a part. `from`: the place that it leaves.
    fn put(&mut self, design: &Value, item: Value, from: Option<Spot>, a: &Args, first_by_default: bool) -> Result<()> {
        let (before, after) = (a.str("before"), a.str("after"));
        let to = match (before.or(after), a.str("part")) {
            (Some(anchor), _) => {
                let s = self.find(design, anchor)?;
                if from == Some(s) {
                    return Err(bad_args("The block cannot stand beside itself"));
                }
                Spot { at: s.at + usize::from(before.is_none()), ..s }
            }
            (None, Some(name)) => {
                let part = self.parts.iter().position(|(n, _)| n.eq_ignore_ascii_case(name.trim())).ok_or_else(|| {
                    let all: Vec<&str> = self.parts.iter().map(|(n, _)| n.as_str()).collect();
                    bad_args(format!("«{}» has no part «{name}»", self.root)).hint(format!("It has: {}", all.join(", ")))
                })?;
                Spot { part, group: None, at: self.parts[part].1.len() }
            }
            (None, None) if first_by_default => Spot { part: 0, group: None, at: 0 },
            _ => return Err(bad_args("Give before, after or part")),
        };
        if to.group.is_some() && is_group(&item) {
            return Err(bad_args("A group of blocks cannot stand inside another group"));
        }
        // The old place stays as an empty one until the block has its new place: the other numbers must not move.
        if let Some(s) = from {
            self.list(s)[s.at] = Value::Null;
        }
        self.list(to).insert(to.at, item);
        for (_, list) in &mut self.parts {
            list.retain(|x| !x.is_null());
            for inner in list.iter_mut().filter_map(|x| x.get_mut("blocks")?.as_array_mut()) {
                inner.retain(|x| !x.is_null());
            }
        }
        Ok(())
    }

    /// The lists that are different now.
    fn changes(&self, old: &Layout) -> Vec<Change> {
        let path = |name: &str| format!("{}.sections.{name}.blocks", self.root);
        let pairs = self.parts.iter().zip(&old.parts).filter(|(new, old)| new.1 != old.1);
        pairs.map(|(new, old)| (path(&new.0), json!(old.1), json!(new.1))).collect()
    }

    /// `{"main": ["banner_line_1", "brands"]}`: the new order of the changed parts.
    fn order(&self, old: &Layout) -> Map<String, Value> {
        let all = self.all();
        let of = |n: usize| all.iter().filter(|(s, ..)| s.part == n).map(|(_, w, _)| json!(w)).collect::<Vec<_>>();
        let changed = |n: &usize| self.parts[*n].1 != old.parts[*n].1;
        (0..self.parts.len()).filter(changed).map(|n| (self.parts[n].0.clone(), json!(of(n)))).collect()
    }
}

/// The page of the call on every device that has it. The menu is only on phones, the footer only on computers.
fn pages(d: &Value, a: &Args) -> Result<Vec<(&'static str, Layout)>> {
    let word = a.str("page").unwrap_or("home");
    let part = PAGES.iter().find(|p| p.word == word).map_or(HOME, |p| p.root);
    let asked = DEVICES.into_iter().filter(|x| a.str("device").is_none_or(|y| y == *x));
    let list: Vec<_> = asked.filter_map(|x| Some((x, Layout::of(d, &root(part, x))?))).collect();
    if list.is_empty() {
        let on = DEVICES.into_iter().find(|x| Layout::of(d, &root(part, x)).is_some());
        return Err(not_found(format!("This design has no blocks for the page «{word}» here"))
            .hint(on.map_or("horoshop_admin_design_blocks shows the pages".into(), |x| format!("It is only on device={x}"))));
    }
    Ok(list)
}

async fn blocks(c: &Ctx, a: &Args) -> Result<Value> {
    let d = c.admin().design().await?;
    let mut out = json!({ "page": a.str("page").unwrap_or("home") });
    for (device, page) in pages(&d, a)? {
        out[device] = page.show(&d);
    }
    Ok(out)
}

/// What one call changes on one device: the lists of blocks and the switch.
fn move_on(d: &Value, old: &Layout, a: &Args) -> Result<(Vec<Change>, Map<String, Value>)> {
    let mut new = old.clone();
    let want = a.need("block")?;
    let now = old.find(d, want);
    let mut item = match (&now, old.unused(d).into_iter().find(|w| w.eq_ignore_ascii_case(want.trim()))) {
        (Ok(s), _) => new.list(*s)[s.at].clone(),
        (_, Some(word)) => json!({ "source": "self", "path": format!("{}.components.{word}", old.root) }),
        (Err(e), None) => return Err(e.clone()),
    };
    let now = now.ok();
    let mut changes = Vec::new();
    if let Some(on) = a.bool("on") {
        match switch(d, &item) {
            Switch::Design(path, was) if was != on => changes.push((path, json!(was), json!(on))),
            Switch::Inside(was) if was != on => {
                item["enabled"] = json!(on);
                if let Some(s) = now {
                    new.list(s)[s.at] = item.clone();
                }
            }
            Switch::Store(field) => {
                return Err(rejected(format!("The setting «{field}» of the store turns this block on"))
                    .hint("Change it with horoshop_admin_record_save entity=settings, horoshop_admin_settings_get shows the names"));
            }
            _ => {}
        }
    }
    if ["before", "after", "part"].iter().any(|k| a.has(k)) {
        new.put(d, item, now, a, false)?;
    } else if now.is_none() {
        return Err(bad_args(format!("«{want}» stands nowhere on this page")).hint("Give before, after or part to put it on the page"));
    }
    changes.extend(new.changes(old));
    Ok((changes, new.order(old)))
}

/// One switch can work on both devices. A call for one of them must not change the other one.
fn one_device(d: &Value, a: &Args, changes: &[Change]) -> Result<()> {
    let Some(device) = a.str("device") else { return Ok(()) };
    let mut both = a.0.clone();
    both.shift_remove("device");
    let other: Vec<Layout> = pages(d, &Args(both))?.into_iter().filter(|(x, _)| *x != device).map(|(_, l)| l).collect();
    let used = |path: &str| other.iter().flat_map(Layout::all).any(|(.., i)| matches!(switch(d, i), Switch::Design(p, _) if p == path));
    let Some((path, ..)) = changes.iter().find(|(p, was, _)| was.is_boolean() && used(p)) else { return Ok(()) };
    let stay = if device == "phone" { "computer" } else { "phone" };
    Err(bad_args(format!("«{path}» is one switch for computers and phones")).hint(match path.strip_prefix("banners.") {
        Some(p) => format!("horoshop_admin_banner_place_set section={} showOn={stay} hides it only here", p.trim_end_matches(".enabled")),
        None => "Without device the block changes on both".into(),
    }))
}

/// What the call could not do on one device.
fn not_done(failed: &[(&str, Error)]) -> Value {
    failed.iter().map(|(device, e)| (device.to_string(), json!(e.to_string()))).collect::<Map<_, _>>().into()
}

async fn block_move(c: &Ctx, a: &Args) -> Result<Value> {
    if !["before", "after", "part", "on"].iter().any(|k| a.has(k)) {
        return Err(bad_args("Say where the block goes: before, after or part. Or on"));
    }
    let d = c.admin().design().await?;
    let pages = pages(&d, a)?;
    let (mut changes, mut failed): (Vec<Change>, Vec<(&str, Error)>) = (Vec::new(), Vec::new());
    let mut out = json!({ "page": a.str("page").unwrap_or("home") });
    for (device, page) in &pages {
        match move_on(&d, page, a) {
            Ok((list, order)) => {
                if !order.is_empty() {
                    out[*device] = Value::Object(order);
                }
                // A place for banners has one switch for both devices.
                changes.extend(list.into_iter().filter(|(p, ..)| !changes.iter().any(|(x, ..)| x == p)).collect::<Vec<_>>());
            }
            Err(e) => failed.push((*device, e)),
        }
    }
    if failed.len() == pages.len() {
        return Err(failed.swap_remove(0).1);
    }
    one_device(&d, a, &changes)?;
    if !failed.is_empty() {
        out["notDone"] = not_done(&failed);
    }
    let switched: Vec<Value> =
        changes.iter().filter(|(_, was, _)| was.is_boolean()).map(|(p, was, new)| json!({ "path": p, "from": was, "to": new })).collect();
    if !switched.is_empty() {
        out["switch"] = json!(switched);
    }
    if changes.is_empty() {
        out["note"] = json!("The block already stands there");
        return Ok(out);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    let list: Vec<_> = changes.iter().map(|(p, _, v)| (p.clone(), v.clone())).collect();
    design::save(c, &d, &list, &changes, &mut out).await?;
    Ok(out)
}

/// A name for a new place. The banners of a place that is gone still have its name, so it is not free.
fn new_place(design: &Value, banners: &[Banner]) -> String {
    let names = design[BANNERS].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).chain(banners.iter().map(|b| b.section.as_str()));
    let last = names.filter_map(|n| n.strip_prefix(PLACE)?.parse::<u32>().ok()).max().unwrap_or(0);
    format!("{PLACE}{}", last + 1)
}

/// The place as the editor of the panel makes it. It looks like the other places of the store.
fn blank_place(design: &Value, key: &str) -> Value {
    let like = design[BANNERS].as_object().and_then(|m| m.values().next()).map(|v| &v["props"]);
    let of = |k: &str| like.and_then(|p| p[k].as_str()).unwrap_or("0px");
    json!({ "title": "Banner", "type": "banner", "name": "banner_improved", "section_name": key, "enabled": true, "skin": "block",
        "props": { "size": "m", "gaps": of("gaps"), "radius": of("radius"), "mobile_layout": "slider" } })
}

/// What a call makes of a place: the new design, the changes, the devices that do not have the block of the call.
type Placed = (Value, Vec<Change>, Vec<(&'static str, Error)>);

fn with_place(design: &Value, key: &str, a: &Args) -> Result<Placed> {
    let path = format!("{BANNERS}.{key}");
    // A design without places has an empty list here, not a group.
    let none = json!({});
    let old = Some(&design[BANNERS]).filter(|v| v.is_object()).unwrap_or(&none);
    let is_new = old.get(key).is_none();
    let mut after = design.clone();
    if a.flag("remove") {
        if let Some(m) = after[BANNERS].as_object_mut() {
            m.shift_remove(key);
        }
    } else if let Some(v) = at_mut(&mut after, &path) {
        if is_new {
            *v = blank_place(design, key);
        }
        if let Some(form) = a.str("form") {
            v["skin"] = json!(form);
        }
        for (param, field) in [("size", "size"), ("gaps", "gaps"), ("radius", "radius"), ("phoneLayout", "mobile_layout")] {
            if let Some(x) = a.str(param)
                && let Some(now) = at_mut(v, &format!("props.{field}"))
            {
                *now = json!(x);
            }
        }
        if let Some(on) = a.bool("on") {
            v["enabled"] = json!(on);
        }
    }
    let mut changes = Vec::new();
    diff(old, &after[BANNERS], BANNERS, true, &mut changes);
    let moves = a.has("before") || a.has("after");
    let (mut tried, mut missed) = (0, Vec::new());
    for device in DEVICES {
        let Some(page) = Layout::of(design, &root(HOME, device)) else { continue };
        let (mut new, now) = (page.clone(), page.find(design, key).ok());
        let wanted = !a.flag("remove") && a.str("showOn").map_or(is_new || now.is_some(), |x| x == "any" || x == device);
        match now {
            Some(s) if !wanted => {
                new.list(s).remove(s.at);
            }
            _ if wanted && (now.is_none() || moves) => {
                tried += 1;
                if let Err(e) = new.put(design, json!({ "source": "self", "path": path }), now, a, !moves) {
                    missed.push((device, e));
                }
            }
            _ => {}
        }
        for (path, was, list) in new.changes(&page) {
            if let Some(v) = at_mut(&mut after, &path) {
                *v = list.clone();
            }
            changes.push((path, was, list));
        }
    }
    // One device can be without the block of before. When no device has it, the call is wrong.
    if tried > 0 && missed.len() == tried {
        return Err(missed.swap_remove(0).1);
    }
    Ok((after, changes, missed))
}

/// The banners that need the form of their place. Buyers see only the ones that are on, so these take the first positions.
fn new_forms(place: &Place, banners: &[Banner]) -> Vec<Banner> {
    let (on, off): (Vec<&Banner>, Vec<&Banner>) = banners.iter().filter(|b| b.section == place.section).partition(|b| b.enabled);
    let all = on.into_iter().chain(off).enumerate();
    all.map(|(n, b)| (b, place.form_of(b, n))).filter(|(b, form)| b.template != *form).map(|(b, form)| Banner { template: form, ..b.clone() }).collect()
}

async fn place_set(c: &Ctx, a: &Args) -> Result<Value> {
    let (before, banners) = tokio::try_join!(c.admin().design(), c.admin().banners())?;
    let key = match a.str("section").map(str::trim) {
        Some(s) if before[BANNERS].get(s).is_some() => s.to_string(),
        Some(s) => {
            let all: Vec<&String> = before[BANNERS].as_object().into_iter().flatten().map(|(k, _)| k).collect();
            return Err(bad_args(format!("The home page has no place «{s}»")).hint(format!("It has: {all:?}. Leave section out to make a new one")));
        }
        None if a.flag("remove") => return Err(bad_args("Say which section goes away")),
        None => new_place(&before, &banners),
    };
    let (after, changes, missed) = with_place(&before, &key, a)?;
    let place = places(&after).into_iter().find(|p| p.section == key);
    let forms = place.as_ref().filter(|_| a.has("form")).map(|p| new_forms(p, &banners)).unwrap_or_default();
    let mut out = json!({ "section": key });
    if let Some(p) = &place {
        out["place"] = p.describe();
    }
    for device in DEVICES {
        let of = |design| Layout::of(design, &root(HOME, device));
        if let (Some(new), Some(old)) = (of(&after), of(&before))
            && new != old
        {
            out[device] = Value::Object(new.order(&old));
        }
    }
    if !missed.is_empty() {
        out["notDone"] = not_done(&missed);
    }
    let ids = |list: &[Banner]| list.iter().map(|b| b.id).collect::<Vec<_>>();
    if !forms.is_empty() {
        out["bannersInTheNewForm"] = json!(ids(&forms));
        out["note"] = json!("Look at the pictures of these banners: their size was for the old form");
    }
    if a.flag("remove") {
        let left: Vec<Banner> = banners.iter().filter(|b| b.section == key).cloned().collect();
        out["bannersWithoutPlace"] = json!(ids(&left));
    }
    if changes.is_empty() && forms.is_empty() {
        out["note"] = json!("The place already looks like this");
        return Ok(out);
    }
    out["changes"] = changes.iter().filter(|(p, ..)| !p.ends_with(".blocks")).map(|(p, was, new)| json!({ "path": p, "from": was, "to": new })).collect();
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    if !changes.is_empty() {
        design::save(c, &before, &to_write(&after, &changes), &changes, &mut out).await?;
    }
    if !forms.is_empty() {
        gallery::keep(c, &banners, &gallery::with(&banners, &forms), &mut out);
        // The design is already on the site: its changeId must reach the caller.
        match gallery::save_all(c, &forms).await {
            Ok(()) => out["saved"] = json!(true),
            Err(e) => out["bannersNotDone"] = json!(format!("{e}. The same call one more time does the rest")),
        }
    }
    if a.str("section").is_none() {
        out["next"] = json!(format!("Fill it: horoshop_admin_banner_create section={key}. An empty place shows nothing"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(path: &str) -> Value {
        json!({ "source": "self", "path": path })
    }

    fn design() -> Value {
        let own = |list: &[(&str, &str, bool)], root: &str| -> (Vec<Value>, Map<String, Value>) {
            let blocks = list.iter().map(|(w, ..)| link(&format!("{root}.components.{w}"))).collect();
            (blocks, list.iter().map(|(w, kind, on)| (w.to_string(), json!({ "type": kind, "enabled": on }))).collect())
        };
        let (mut home, parts) = own(&[("showcase", "showcase", true), ("brands", "brands", false), ("news", "articles", true)], "homepage");
        home.insert(0, link("banners.banner_line_1"));
        let (mut phone, phone_parts) = own(&[("showcase", "showcase", true), ("news", "articles", true)], "mobile.homepage");
        phone.push(link("banners.banner_line_1"));
        let mut d = json!({
            "banners": { "banner_line_1": { "type": "banner", "title": "Верх", "enabled": true, "skin": "2x", "props": { "size": "l", "gaps": "16px", "radius": "8px" } } },
            "homepage": { "sections": { "main": { "blocks": home } }, "components": parts },
            "mobile": { "homepage": { "sections": { "main": { "blocks": phone } }, "components": phone_parts } },
            "product": {
                "sections": { "top": { "blocks": [] }, "right": { "blocks": [
                    { "type": "group", "enabled": true, "showTabs": true, "layout": "tabs", "blocks": [link("product.components.price"), link("product.components.gift")] },
                    { "type": "raw", "enabled": false, "title": "Доставка", "content": { "source": "db", "field_name": "info_delivery" } },
                ] } },
                "components": { "price": { "type": "price", "enabled": { "source": "self", "path": "common.price" } },
                    "gift": { "type": "gift", "enabled": { "source": "db", "field_name": "gifts_enabled" } } },
            },
            "common": { "price": true },
        });
        d["homepage"]["components"]["reviews"] = json!({ "type": "reviews", "enabled": true });
        d
    }

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    fn order(changes: &Map<String, Value>, part: &str) -> String {
        changes[part].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_page_shows_its_blocks_with_the_names_of_the_panel() {
        let d = design();
        let home = Layout::of(&d, "homepage").unwrap().show(&d);
        assert_eq!(home["parts"]["main"][0], json!({ "block": "banner_line_1", "name": "Банер: Верх" }));
        assert_eq!(home["parts"]["main"][2], json!({ "block": "brands", "name": "Бренди", "on": false }));
        assert_eq!(home["unused"], json!(["reviews"]));
        let product = Layout::of(&d, "product").unwrap().show(&d);
        assert_eq!(product["parts"]["top"], json!([]));
        let group = &product["parts"]["right"][0];
        assert_eq!((&group["block"], &group["look"], &group["blocks"][0]["block"]), (&json!("right#1"), &json!("tabs"), &json!("price")));
        assert_eq!(group["blocks"][1]["on"], "setting gifts_enabled of the store");
        assert_eq!(product["parts"]["right"][1], json!({ "block": "info_delivery", "name": "Доставка", "on": false }));
    }

    #[test]
    fn a_block_moves_before_after_and_to_another_part() {
        let d = design();
        let go = |part: &str, device: &str, a: Value| move_on(&d, &Layout::of(&d, &root(part, device)).unwrap(), &args(a));
        assert_eq!(order(&go(HOME, "computer", json!({ "block": "news", "before": "showcase" })).unwrap().1, "main"), "banner_line_1 news showcase brands");
        assert_eq!(
            order(&go(HOME, "computer", json!({ "block": "banner_line_1", "after": "Бренди" })).unwrap().1, "main"),
            "showcase brands banner_line_1 news"
        );
        assert_eq!(
            order(&go(HOME, "computer", json!({ "block": "reviews", "after": "news" })).unwrap().1, "main"),
            "banner_line_1 showcase brands news reviews"
        );
        let (changes, to_top) = go("product", "computer", json!({ "block": "gift", "part": "top" })).unwrap();
        assert_eq!((order(&to_top, "top"), order(&to_top, "right")), ("gift".into(), "right#1 price info_delivery".into()));
        assert_eq!(changes.iter().map(|(p, ..)| p.as_str()).collect::<Vec<_>>(), ["product.sections.top.blocks", "product.sections.right.blocks"]);
        assert_eq!(
            order(&go("product", "computer", json!({ "block": "info_delivery", "before": "gift" })).unwrap().1, "right"),
            "right#1 price info_delivery gift"
        );
        assert_eq!(
            order(&go("product", "computer", json!({ "block": "right#1", "after": "info_delivery" })).unwrap().1, "right"),
            "info_delivery right#1 price gift"
        );
        assert!(go("product", "computer", json!({ "block": "right#1", "before": "gift" })).is_err(), "a group inside itself");
        assert!(go(HOME, "computer", json!({ "block": "news", "before": "news" })).is_err());
        assert!(go(HOME, "computer", json!({ "block": "reviews", "on": true })).is_err(), "it stands nowhere, so on alone shows nothing");
        assert!(go(HOME, "phone", json!({ "block": "brands", "before": "news" })).unwrap_err().hint.unwrap().contains("showcase, news, banner_line_1"));
    }

    #[test]
    fn a_block_goes_on_and_off_where_its_switch_is() {
        let d = design();
        let go = |part: &str, a: Value| move_on(&d, &Layout::of(&d, part).unwrap(), &args(a)).map(|(c, _)| c);
        assert_eq!(go(HOME, json!({ "block": "brands", "on": true })).unwrap(), [("homepage.components.brands.enabled".into(), json!(false), json!(true))]);
        assert_eq!(
            go("product", json!({ "block": "price", "on": false })).unwrap(),
            [("common.price".into(), json!(true), json!(false))],
            "a pointer leads to the setting"
        );
        assert!(go("product", json!({ "block": "gift", "on": true })).unwrap_err().message.contains("gifts_enabled"));
        let list = &go("product", json!({ "block": "info_delivery", "on": true })).unwrap()[0].2;
        assert_eq!(list[1]["enabled"], true, "a text of the store has its switch in the list");
        assert!(go(HOME, json!({ "block": "news", "on": true })).unwrap().is_empty());
    }

    #[test]
    fn a_new_place_for_banners_looks_like_the_others() {
        let d = design();
        let old = Banner { id: 7, section: "banner_line_4".into(), template: "image".into(), enabled: true, pages: vec![], sides: vec![], rank: 1 };
        assert_eq!(
            (new_place(&d, &[]), new_place(&d, &[old])),
            ("banner_line_2".into(), "banner_line_5".into()),
            "an old banner must not jump into the new place"
        );
        let (after, changes, missed) = with_place(&d, "banner_line_2", &args(json!({ "form": "3x", "after": "showcase" }))).unwrap();
        let new = &after["banners"]["banner_line_2"];
        assert_eq!((&new["skin"], &new["props"]["gaps"], &new["props"]["size"]), (&json!("3x"), &json!("16px"), &json!("m")));
        assert_eq!(Layout::of(&after, "homepage").unwrap().words().join(" "), "banner_line_1 showcase banner_line_2 brands news");
        assert_eq!(Layout::of(&after, "mobile.homepage").unwrap().words().join(" "), "showcase banner_line_2 news banner_line_1");
        assert_eq!((changes.len(), missed.len()), (3, 0));
        let top = with_place(&d, "banner_line_2", &args(json!({ "showOn": "computer" }))).unwrap().0;
        assert_eq!(Layout::of(&top, "homepage").unwrap().words()[0], "banner_line_2");
        assert_eq!(Layout::of(&top, "mobile.homepage"), Layout::of(&d, "mobile.homepage"));
        let (near_brands, _, missed) = with_place(&d, "banner_line_2", &args(json!({ "before": "brands" }))).unwrap();
        assert_eq!(Layout::of(&near_brands, "mobile.homepage"), Layout::of(&d, "mobile.homepage"));
        assert!(not_done(&missed)["phone"].as_str().unwrap().contains("brands"), "the answer says that the phone has no such block");
        let mut empty = d.clone();
        empty["banners"] = json!([]);
        let bare = json!({ "banners": { "banner_line_1": { "skin": "block", "props": [] } } });
        assert_eq!(with_place(&bare, "banner_line_1", &args(json!({ "size": "s" }))).unwrap().0["banners"]["banner_line_1"]["props"], json!({ "size": "s" }));
        let (first, changes, _) = with_place(&empty, "banner_line_1", &args(json!({ "form": "2x", "showOn": "computer" }))).unwrap();
        assert_eq!((&first["banners"]["banner_line_1"]["skin"], changes[0].0.as_str()), (&json!("2x"), "banners.banner_line_1"), "a design without places");
    }

    #[test]
    fn a_wrong_block_does_not_leave_a_place_in_the_air() {
        let d = design();
        for (key, a) in [
            ("banner_line_2", json!({ "before": "nothing" })),
            ("banner_line_2", json!({ "before": "nothing", "showOn": "computer" })),
            ("banner_line_1", json!({ "before": "nothing", "showOn": "computer" })),
            ("banner_line_1", json!({ "before": "banner_line_1" })),
        ] {
            assert!(with_place(&d, key, &args(a.clone())).is_err(), "{key} {a}");
        }
    }

    #[test]
    fn groups_keep_their_numbers_while_one_of_them_moves() {
        let mut d = design();
        let group = |word: &str| json!({ "type": "group", "blocks": [link(&format!("product.components.{word}"))] });
        d["product"]["sections"]["right"]["blocks"] = json!([group("one"), group("two"), group("three")]);
        let page = Layout::of(&d, "product").unwrap();
        let go = |a: Value| order(&move_on(&d, &page, &args(a)).unwrap().1, "right");
        assert_eq!(go(json!({ "block": "right#1", "after": "right#2" })), "right#1 two right#2 one right#3 three");
        assert_eq!(go(json!({ "block": "right#1", "after": "right#3" })), "right#1 two right#2 three right#3 one");
        assert_eq!(go(json!({ "block": "right#3", "before": "right#1" })), "right#1 three right#2 one right#3 two");
        assert_eq!(go(json!({ "block": "three", "before": "right#1" })), "three right#1 one right#2 two right#3");
        assert_eq!(go(json!({ "block": "one", "after": "three" })), "right#1 right#2 two right#3 three one");
    }

    #[test]
    fn a_page_of_one_device_and_a_switch_of_both() {
        let mut d = design();
        d["mobile"]["menu"] = json!({ "sections": { "top": { "blocks": [link("mobile.menu.components.login")] } }, "components": { "login": { "type": "login", "enabled": true } } });
        let of = |a: Value| pages(&d, &args(a)).map(|l| l.into_iter().map(|(x, _)| x).collect::<Vec<_>>());
        assert_eq!((of(json!({})).unwrap(), of(json!({ "page": "menu" })).unwrap()), (vec!["computer", "phone"], vec!["phone"]));
        assert!(of(json!({ "page": "menu", "device": "computer" })).unwrap_err().hint.unwrap().contains("device=phone"));
        let check = |a: Value| {
            let a = args(a);
            let list = pages(&d, &a)?.iter().flat_map(|(_, l)| move_on(&d, l, &a).unwrap().0).collect::<Vec<_>>();
            one_device(&d, &a, &list)
        };
        let both = check(json!({ "block": "banner_line_1", "on": false, "device": "phone" })).unwrap_err();
        assert!(both.hint.unwrap().contains("section=banner_line_1 showOn=computer"), "the place has one switch");
        assert!(
            check(json!({ "block": "banner_line_1", "on": false })).is_ok() && check(json!({ "block": "showcase", "on": false, "device": "phone" })).is_ok()
        );
    }

    #[test]
    fn a_place_changes_its_form_and_goes_away() {
        let d = design();
        let (after, changes, _) = with_place(&d, "banner_line_1", &args(json!({ "form": "blockplus", "size": "l" }))).unwrap();
        assert_eq!(changes, [("banners.banner_line_1.skin".into(), json!("2x"), json!("blockplus"))], "the size is the same, the order is the same");
        let banner =
            |id: i64, form: &str| Banner { id, section: "banner_line_1".into(), template: form.into(), enabled: true, pages: vec![], sides: vec![], rank: id };
        let list = [banner(1, "image_2x"), banner(2, "product"), banner(3, "image_2x")];
        let forms: Vec<_> = new_forms(&places(&after)[0], &list).into_iter().map(|b| (b.id, b.template)).collect();
        assert_eq!(forms, [(1, "image_big".to_string()), (3, "image_small".to_string())]);
        let list = [Banner { enabled: false, ..banner(1, "image_2x") }, banner(2, "image_2x"), banner(3, "image_2x")];
        let forms: Vec<_> = new_forms(&places(&after)[0], &list).into_iter().map(|b| (b.id, b.template)).collect();
        assert_eq!(forms, [(2, "image_big".into()), (3, "image_small".into()), (1, "image_small".to_string())], "a hidden banner does not take the big place");
        let (gone, changes, _) = with_place(&d, "banner_line_1", &args(json!({ "remove": true }))).unwrap();
        assert_eq!((changes[0].0.as_str(), &changes[0].2), ("banners.banner_line_1", &Value::Null));
        assert_eq!(to_write(&gone, &changes)[0], ("banners".into(), json!({})), "the store removes nothing, so the whole group goes");
        assert!(!Layout::of(&gone, "mobile.homepage").unwrap().words().contains(&"banner_line_1".to_string()));
    }
}
