//! The design of a store: the settings of the theme, their history and the store's own CSS.

use super::session::{Admin, CHECKCODE};
use crate::error::{Error, Kind, Result, not_found, rejected, unexpected};
use crate::html;
use crate::net::Req;
use reqwest::Method;
use serde_json::{Map, Value, json};

const DESIGN: &str = "/core-api/admin/app-json";
/// Only to read. A PUT here takes a change back, but the store then switches its banners off
/// and puts empty ones in their place.
const HISTORY: &str = "/core-api/admin/app-json-log";
const EDITOR: &str = "/adminLegacy/utils/edit-client-styles.php";
const BUILD: &str = "/out/utils/scss/";

/// The store's own CSS. The panel keeps one text for computers and one for phones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Styles {
    pub desktop: String,
    pub mobile: String,
}

/// The two texts of the editor page. None: this store has no CSS editor.
fn styles_of(page: &str) -> Option<Styles> {
    let side = |id: &str| {
        let t = html::tags(page).find(|t| t.opens("div") && t.raw_attr("id") == Some(id) && t.has_class("editor"))?;
        let body = html::inner(page, &t);
        // The text sits in a hidden block inside the editor.
        let inner = html::tags(body).find(|t| t.opens("div")).map_or(body, |t| html::inner(body, &t));
        Some(html::decode(inner).into_owned())
    };
    Some(Styles { desktop: side("default")?, mobile: side("mobile")? })
}

impl Admin {
    /// All settings of the theme.
    pub async fn design(&self) -> Result<Value> {
        let v = self.core(Req::get_json(DESIGN)).await?["json"].take();
        if v.is_object() { Ok(v) } else { Err(unexpected("The panel gave no design settings")) }
    }

    /// Writes only these paths. The store builds the styles of the theme by itself.
    pub async fn design_put(&self, changes: &[(String, Value)]) -> Result<()> {
        let list: Vec<Value> = changes.iter().map(|(path, value)| json!({ "path": path, "value": value })).collect();
        let r = self.core(Req::json(Method::PUT, DESIGN, &json!({ "appJson": list }))).await?;
        match r["status"].as_str() {
            Some(s) if s.contains("fail") => Err(rejected(format!("The store could not build the styles with these values: {s}")).details(r)),
            _ => Ok(()),
        }
    }

    pub async fn design_history(&self, limit: usize) -> Result<(Vec<Value>, u64)> {
        let v = self.core(Req::get_json(format!("{HISTORY}/list?page=1&perPage={limit}"))).await?;
        let items = v["items"].as_array().cloned().ok_or_else(|| unexpected("The panel gave no history of the design"))?;
        Ok((items, v["metadata"]["totalEntities"].as_u64().unwrap_or(0)))
    }

    /// None: the store has no editor of CSS, so its CSS is not known.
    pub async fn styles(&self) -> Result<Option<Styles>> {
        match self.page(format!("{EDITOR}?checkcode={CHECKCODE}")).await {
            Ok(p) => Ok(styles_of(&p)),
            Err(e) if e.kind == Kind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn styles_put(&self, s: &Styles) -> Result<()> {
        let f = [
            ("load", "saveStyles"),
            ("type", "client"),
            ("content[desktop]", s.desktop.as_str()),
            ("content[mobile]", s.mobile.as_str()),
            ("checkcode", CHECKCODE),
        ];
        self.post_form("/adminLegacy/js/lookup.php", &f).await?.done("The CSS was not saved")?;
        self.build_styles("clients").await
    }

    /// Asks the store to build its style files: `clients` the store's own CSS, `ajax` the theme.
    pub async fn build_styles(&self, what: &str) -> Result<()> {
        let req = Req::post_form(BUILD, &[(what, "")]).header("x-csrf-token", self.csrf().await?).header("x-requested-with", "XMLHttpRequest");
        let r = self.ajax(req).await?;
        let words = if r.body.is_null() { html::text(&r.text) } else { r.message() };
        let failed = r.http >= 400 || r.status == "ERROR" || words.to_lowercase().contains("error");
        if failed {
            return Err(Error::new(
                Kind::Rejected,
                format!("The store did not build the styles: HTTP {} {}", r.http, words.chars().take(300).collect::<String>()),
            ));
        }
        Ok(())
    }
}

/// The part of the design at `common.style.button`.
pub fn at<'a>(design: &'a Value, path: &str) -> Result<&'a Value> {
    let mut v = design;
    let mut done: Vec<&str> = Vec::new();
    for key in path.split('.').filter(|k| !k.is_empty()) {
        let next = match v {
            Value::Object(m) => m.get(key),
            Value::Array(l) => key.parse::<usize>().ok().and_then(|n| l.get(n)),
            _ => None,
        };
        v = next.ok_or_else(|| {
            let has: Vec<String> = v.as_object().map(|m| m.keys().filter(|k| *k != "payment").cloned().collect()).unwrap_or_default();
            let place = if done.is_empty() { "The design".to_string() } else { format!("«{}»", done.join(".")) };
            not_found(format!("{place} has no «{key}»")).hint(if has.is_empty() {
                "It is a value, not a group".into()
            } else {
                format!("It has: {}", has.join(", "))
            })
        })?;
        done.push(key);
    }
    Ok(v)
}

/// One changed setting: its path, the old value and the new one.
pub type Change = (String, Value, Value);

/// Goes through the patch: groups are merged, values and lists are replaced.
/// `whole`: the patch is the complete group, so a value that it does not have goes away.
pub fn diff(now: &Value, patch: &Value, path: &str, whole: bool, out: &mut Vec<Change>) {
    match (now, patch) {
        (Value::Object(old), Value::Object(new)) => {
            for (k, v) in new {
                diff(old.get(k).unwrap_or(&Value::Null), v, &format!("{path}.{k}"), whole, out);
            }
            for (k, v) in old.iter().filter(|(k, _)| whole && !new.contains_key(*k)) {
                out.push((format!("{path}.{k}"), v.clone(), Value::Null));
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push((path.to_string(), a.clone(), b.clone())),
    }
}

/// Everything that is different between two states of the whole design.
pub fn whole_diff(before: &Value, after: &Value) -> Vec<Change> {
    let mut out = Vec::new();
    diff(before, after, "", true, &mut out);
    out.iter_mut().for_each(|(path, ..)| *path = path.trim_start_matches('.').to_string());
    out
}

/// One value from before a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Old {
    pub path: String,
    /// None: the design did not have it.
    pub was: Option<Value>,
    /// What the change made of a list. Later changes can put more blocks in the same list.
    pub list: Option<Vec<Value>>,
}

pub fn old_values(before: &Value, changes: &[Change]) -> Vec<Old> {
    let one =
        |(path, was, new): &Change| Old { path: path.clone(), was: at(before, path).ok().cloned(), list: new.as_array().filter(|_| was.is_array()).cloned() };
    changes.iter().map(one).collect()
}

/// A value to change. The groups on the way to it appear. An empty group of the store is an empty list.
pub fn at_mut<'a>(design: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    let mut v = design;
    for key in path.split('.') {
        if !v.is_object() && v.as_array().is_none_or(Vec::is_empty) {
            *v = json!({});
        }
        v = match v {
            Value::Array(l) => l.get_mut(key.parse::<usize>().ok()?)?,
            v => &mut v[key],
        };
    }
    Some(v)
}

/// The items that two lists have in the same order: their numbers in the first list and in the second one.
fn common(a: &[Value], b: &[Value]) -> (Vec<usize>, Vec<usize>) {
    let mut best = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, j) in (0..a.len()).rev().flat_map(|i| (0..b.len()).rev().map(move |j| (i, j))) {
        best[i][j] = if a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
    }
    let (mut i, mut j, mut same) = (0, 0, (Vec::new(), Vec::new()));
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            same.0.push(i);
            same.1.push(j);
            (i, j) = (i + 1, j + 1);
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    same
}

/// A list without one change: the change made `new` from `was`, later changes made `now`. The blocks
/// of the later changes stay. None: a later change made the same group of blocks different.
fn undo(now: &[Value], was: &[Value], new: &[Value]) -> Option<Vec<Value>> {
    let same = common(was, new);
    let mut out = now.to_vec();
    let mut later = Vec::new();
    for item in new.iter().enumerate().filter(|(n, _)| !same.1.contains(n)).map(|(_, x)| x) {
        match out.iter().position(|x| x == item) {
            Some(n) => drop(out.remove(n)),
            None if item["blocks"].is_array() => return None,
            None => later.push(item),
        }
    }
    // A block that a later change took away stays away.
    for (n, item) in was.iter().enumerate().filter(|(n, x)| !same.0.contains(n) && !later.contains(x)) {
        let over = was[..n].iter().rev().find_map(|x| out.iter().position(|y| y == x));
        out.insert(over.map_or(0, |at| at + 1), item.clone());
    }
    Some(out)
}

/// The design of today without one change, and the lists where a later change goes away with it.
pub fn without(now: &Value, old: &[Old]) -> (Value, Vec<String>) {
    let (mut then, mut lost) = (now.clone(), Vec::new());
    for Old { path, was, list } in old {
        match (was, path.rsplit_once('.')) {
            (Some(was), _) => {
                let Some(v) = at_mut(&mut then, path) else { continue };
                let merged = match (&*v, was, list) {
                    (Value::Array(now), Value::Array(was), Some(new)) if now != new => {
                        let list = undo(now, was, new).map(Value::Array);
                        if list.is_none() {
                            lost.push(path.clone());
                        }
                        list
                    }
                    _ => None,
                };
                *v = merged.unwrap_or_else(|| was.clone());
            }
            (None, Some((group, key))) if at(&then, path).is_ok() => {
                if let Some(Value::Object(m)) = at_mut(&mut then, group) {
                    m.shift_remove(key);
                }
            }
            _ => {}
        }
    }
    (then, lost)
}

/// What to write so that these paths are as in this design. A path that it does not have goes
/// with the group above it: the store writes values, it does not remove them.
pub fn to_write(design: &Value, changes: &[Change]) -> Vec<(String, Value)> {
    let there = |path: &str| {
        let mut p = path;
        while at(design, p).is_err() {
            p = p.rsplit_once('.')?.0;
        }
        Some(p.to_string())
    };
    let paths: Vec<String> = changes.iter().filter_map(|(p, ..)| there(p)).collect();
    let inside = |p: &str| paths.iter().any(|group| p.strip_prefix(group.as_str()).is_some_and(|rest| rest.starts_with('.')));
    let mut out: Vec<(String, Value)> = Vec::new();
    for p in &paths {
        if !inside(p)
            && !out.iter().any(|(x, _)| x == p)
            && let Ok(v) = at(design, p)
        {
            out.push((p.clone(), v.clone()));
        }
    }
    out
}

/// True when the store kept this value. An empty group comes back as an empty list, or not at all.
pub fn kept(after: &Value, path: &str, value: &Value) -> bool {
    let empty = |v: &Value| v.is_null() || v.as_object().is_some_and(Map::is_empty) || v.as_array().is_some_and(Vec::is_empty);
    let mut lost = Vec::new();
    diff(at(after, path).unwrap_or(&Value::Null), value, path, true, &mut lost);
    lost.iter().all(|(_, now, wanted)| empty(now) && empty(wanted))
}

/// Looks for a broken CSS before it breaks the store: brackets, quotes and comments.
pub fn check_css(css: &str) -> std::result::Result<(), String> {
    let b = css.as_bytes();
    let line = |i: usize| css[..i].matches('\n').count() + 1;
    let mut open: Vec<(u8, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'*') => match css[i + 2..].find("*/") {
                Some(end) => i += end + 3,
                None => return Err(format!("line {}: the comment does not close", line(i))),
            },
            // A line comment of SCSS, but not the slashes of an address.
            b'/' if b.get(i + 1) == Some(&b'/') && (i == 0 || b[i - 1] != b':') && open.last().is_none_or(|(c, _)| *c != b'(') => {
                i = css[i..].find('\n').map_or(b.len(), |n| i + n);
            }
            q @ (b'"' | b'\'') => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\n' {
                        return Err(format!("line {}: the quote does not close", line(start)));
                    }
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if i >= b.len() {
                    return Err(format!("line {}: the quote does not close", line(start)));
                }
            }
            c @ (b'{' | b'(' | b'[') => open.push((c, i)),
            c @ (b'}' | b')' | b']') => {
                let want = match c {
                    b'}' => b'{',
                    b')' => b'(',
                    _ => b'[',
                };
                match open.pop() {
                    Some((o, _)) if o == want => {}
                    Some((o, at)) => return Err(format!("line {}: «{}» closes «{}» of line {}", line(i), c as char, o as char, line(at))),
                    None => return Err(format!("line {}: «{}» closes nothing", line(i), c as char)),
                }
            }
            b'\\' => i += 1,
            _ => {}
        }
        i += 1;
    }
    match open.last() {
        Some((c, at)) => Err(format!("line {}: «{}» does not close", line(*at), *c as char)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_becomes_changed_paths() {
        let now = json!({ "style": { "background": "#fff", "text": { "main": "#000" } }, "list": [1, 2] });
        let mut out = Vec::new();
        diff(&now, &json!({ "style": { "background": "#111", "text": { "main": "#000" } }, "list": [1], "new": { "a": 1 } }), "common", false, &mut out);
        let paths: Vec<(&str, &Value)> = out.iter().map(|(p, _, v)| (p.as_str(), v)).collect();
        assert_eq!(paths, [("common.style.background", &json!("#111")), ("common.list", &json!([1])), ("common.new", &json!({ "a": 1 }))]);
        // The complete old group also says what goes away.
        let mut back = Vec::new();
        diff(&json!({ "a": 1, "b": 2 }), &json!({ "a": 1 }), "x", true, &mut back);
        assert_eq!(back, [("x.b".to_string(), json!(2), Value::Null)]);
        let v = json!({ "common": now });
        assert_eq!(at(&v, "common.style.text.main").unwrap(), "#000");
        assert_eq!(at(&v, "common.list.1").unwrap(), 2);
        assert!(at(&v, "common.styles").unwrap_err().hint.unwrap().contains("style, list"));
    }

    fn changed(before: &Value, after: &Value) -> Vec<Old> {
        old_values(before, &whole_diff(before, after))
    }

    fn old(path: &str, was: Option<Value>) -> Old {
        Old { path: path.into(), was, list: None }
    }

    fn written(then: &Value, now: &Value) -> Value {
        json!(to_write(then, &whole_diff(now, then)).into_iter().collect::<Map<_, _>>())
    }

    #[test]
    fn a_change_goes_back_and_the_later_ones_stay() {
        let first = json!({ "places": { "a": { "form": "2x" } }, "header": { "color": "#000", "fixed": true }, "list": [1] });
        // One change makes the place b, a later one makes c and changes a.
        let mut second = first.clone();
        second["places"]["b"] = json!({ "form": "3x" });
        second["header"]["color"] = json!("#111");
        let mut third = second.clone();
        third["places"]["c"] = json!({ "form": "4x" });
        third["places"]["a"]["form"] = json!("block");
        let then = without(&third, &changed(&first, &second)).0;
        assert_eq!(then["places"], json!({ "a": { "form": "block" }, "c": { "form": "4x" } }), "only b goes away");
        assert_eq!(
            written(&then, &third),
            json!({ "places": then["places"], "header.color": "#000" }),
            "the store removes nothing, so the group goes without b"
        );
        // A place that went away comes back alone.
        let mut gone = third.clone();
        gone["places"].as_object_mut().unwrap().shift_remove("a");
        let mut later = gone.clone();
        later["places"]["c"]["form"] = json!("2x");
        let then = without(&later, &changed(&third, &gone)).0;
        assert_eq!(written(&then, &later), json!({ "places.a": { "form": "block" } }));
        assert_eq!(then["places"]["c"]["form"], "2x");
    }

    #[test]
    fn a_group_covers_what_is_inside_it() {
        let before = json!({ "header": { "style": { "color": "#000" }, "fixed": true } });
        let mut after = before.clone();
        after["header"]["style"] = json!({ "color": "#fff", "new": { "deep": 1 } });
        after["header"]["fixed"] = json!(false);
        assert_eq!(written(&before, &after), json!({ "header.style": { "color": "#000" }, "header.fixed": true }));
        // The group of an old value can be gone, be empty, or be a value now.
        for now in [json!({}), json!({ "header": [] }), json!({ "header": "no" })] {
            assert_eq!(without(&now, &[old("header.style.color", Some(json!("#000")))]).0, json!({ "header": { "style": { "color": "#000" } } }));
        }
        let top = json!({ "new": 1 });
        assert_eq!(without(&top, &[old("new", None), old("old.x", None)]).0, top, "the whole design is no group to write");
    }

    #[test]
    fn a_list_goes_back_without_the_blocks_of_later_changes() {
        // Letters are blocks. The change made `new` from `was`, a later one made `now`.
        let list = |s: &str| s.split_whitespace().map(|x| json!({ "path": x })).collect::<Vec<_>>();
        let back = |was: &str, new: &str, now: &str| {
            let words = undo(&list(now), &list(was), &list(new)).unwrap();
            words.iter().map(|x| x["path"].as_str().unwrap()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(back("x y", "A x y", "B A x y"), "B x y", "a new place goes, the later one stays");
        assert_eq!(back("x P y", "x y", "x y Q"), "x P y Q", "a place that went away is back at its old place");
        assert_eq!(back("a M b", "a b M", "a b M c"), "a M b c", "a block moves back");
        assert_eq!(back("a M b", "a b M", "a b"), "a b", "a later change took the block away");
        assert_eq!(back("a b c", "c d a", "c d Z a"), "a b c Z", "another design goes, the place that a person made in it stays");
        assert_eq!(back("P a", "a", "b a"), "P b a");
    }

    #[test]
    fn a_group_that_a_later_change_made_different_goes_back_whole() {
        let page = |first: &str, second: &str| json!({ "page": { "blocks": [{ "blocks": [first] }, { "blocks": [second] }] } });
        let change = changed(&page("a", "b"), &page("A", "b"));
        assert_eq!(without(&page("A", "later"), &change), (page("a", "later"), vec![]), "the later change was in another group");
        assert_eq!(without(&page("later", "b"), &change), (page("a", "b"), vec!["page.blocks".to_string()]), "the answer says that both go");
    }

    #[test]
    fn an_empty_group_comes_back_as_a_list() {
        let after = json!({ "banners": [], "x": { "a": [], "b": 1 } });
        assert!(kept(&after, "banners", &json!({})) && kept(&after, "x", &json!({ "a": {}, "b": 1 })) && kept(&after, "x.gone", &json!({})));
        assert!(!kept(&after, "x", &json!({ "a": {}, "b": 2 })) && !kept(&after, "x", &json!({ "b": 1, "c": 1 })) && !kept(&after, "x.gone", &json!(false)));
    }

    #[test]
    fn css_with_a_hole_is_found() {
        for good in [
            "",
            ".a > .b { color: red; }\n/* } */ @media (max-width: 9px) { a::after { content: '}\\''; } }",
            "a { background: url(//x.ua/i.png); } // it's fine\n",
            "a{background:url(https://x.ua)}",
        ] {
            assert_eq!(check_css(good), Ok(()), "{good}");
        }
        assert!(check_css("a {\n color: red;\n").unwrap_err().contains("line 1"));
        assert!(check_css("a { color: red; } }").is_err() && check_css("a { b: (1]; }").is_err());
        assert!(check_css("a { content: 'x; }\n").is_err() && check_css("/* x").is_err());
    }

    #[test]
    fn the_editor_page_gives_both_texts() {
        let page = "<div class=\"editor-content\"><div class=\"editor\" id=\"default\" data-tab><div style=\"display: none;\">.a &gt; .b { content: &quot;x&quot; }</div></div>
            <div class=\"editor\" id=\"mobile\" data-tab style=\"display: none;\"><div style=\"display: none;\"></div></div></div>";
        assert_eq!(styles_of(page), Some(Styles { desktop: ".a > .b { content: \"x\" }".into(), mobile: String::new() }));
        assert_eq!(styles_of("<h1>No access</h1>"), None);
    }
}
