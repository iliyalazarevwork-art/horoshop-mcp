//! The design of a store: the settings of the theme, their history and the store's own CSS.

use super::session::{Admin, CHECKCODE};
use crate::error::{Error, Kind, Result, not_found, rejected, unexpected};
use crate::html;
use crate::net::Req;
use reqwest::Method;
use serde_json::{Value, json};

const DESIGN: &str = "/core-api/admin/app-json";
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

    /// Takes one change of the history back, or gives it again.
    pub async fn design_undo(&self, id: i64) -> Result<()> {
        self.core(Req::json(Method::PUT, HISTORY, &json!({ "logId": id }))).await.map(|_| ())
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

/// Goes through the patch: groups are merged, values and lists are replaced.
/// Gives the changed paths with the old and the new value.
pub fn diff(now: &Value, patch: &Value, path: &str, out: &mut Vec<(String, Value, Value)>) {
    match (now, patch) {
        (Value::Object(old), Value::Object(new)) => {
            for (k, v) in new {
                diff(old.get(k).unwrap_or(&Value::Null), v, &format!("{path}.{k}"), out);
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push((path.to_string(), a.clone(), b.clone())),
    }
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
        diff(&now, &json!({ "style": { "background": "#111", "text": { "main": "#000" } }, "list": [1], "new": { "a": 1 } }), "common", &mut out);
        let paths: Vec<(&str, &Value)> = out.iter().map(|(p, _, v)| (p.as_str(), v)).collect();
        assert_eq!(paths, [("common.style.background", &json!("#111")), ("common.list", &json!([1])), ("common.new", &json!({ "a": 1 }))]);
        let v = json!({ "common": now });
        assert_eq!(at(&v, "common.style.text.main").unwrap(), "#000");
        assert_eq!(at(&v, "common.list.1").unwrap(), 2);
        assert!(at(&v, "common.styles").unwrap_err().hint.unwrap().contains("style, list"));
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
