//! What the content operations share: texts by language, the address of a page and
//! the check that buyers can open it.

use super::Ctx;
use crate::admin::Edit;
use crate::admin::urls::BROWSER_ONLY;
use crate::error::{Result, bad_args};
use crate::net::Req;
use crate::schema::{Args, LANGS, Param, T, fit_object, opt};
use serde_json::{Map, Value, json};

/// A file with more bytes than this is not a payload of texts.
const PAYLOAD_LIMIT: u64 = 2_000_000;

/// The name of a parameter and the name of the form field.
const FIELDS: &[(&str, &str)] = &[
    ("title", "title"),
    ("announce", "announce"),
    ("text", "text"),
    ("h1", "h1_title"),
    ("seoText", "seo_text"),
    ("seoTitle", "seo_title"),
    ("seoKeywords", "seo_keywords"),
    ("seoDescription", "seo_description"),
    ("seo_title", "seo_title"),
    ("seo_keywords", "seo_keywords"),
    ("seo_description", "seo_description"),
];

pub const PAYLOAD: Param = opt("payloadFile", T::Str, "Absolute path of a JSON file with long arguments of this call");
pub const APPEND_LOSS: Param = opt("allowPlaceholderLoss", T::Bool, "true: a new text can lose words like {title}");
pub const VERBOSE: Param = opt("verbose", T::Bool, "Also the full stored texts after the save");

/// One text of one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub lang: &'static str,
    pub id: u8,
    /// The name in the form: `seo_title`, `h1_title`.
    pub raw: &'static str,
    pub value: String,
}

impl Text {
    /// Page bodies live in the extra block, all other texts in `names`.
    pub fn is_body(&self) -> bool {
        matches!(self.raw, "text" | "seo_text")
    }

    pub fn short_name(&self) -> String {
        format!("{}.{}", self.raw, self.lang)
    }

    pub fn field(&self, ns: &str) -> String {
        format!("{ns}[i18n][{}][{}]", self.id, self.raw)
    }

    pub fn put(&self, e: &mut Edit, ns: &str) {
        e.named(self.short_name(), self.field(ns), self.value.clone());
    }
}

fn block(lang: &'static str, id: u8, m: &Map<String, Value>) -> impl Iterator<Item = Text> {
    FIELDS.iter().filter_map(move |(key, raw)| Some(Text { lang, id, raw, value: m.get(*key)?.as_str()?.to_string() }))
}

/// Texts of a call where the top level is Ukrainian and `ru`, `en`… are objects.
pub fn top_and_blocks(a: &Args) -> Vec<Text> {
    let mut out: Vec<Text> = block("ua", 3, &a.0).collect();
    for (lang, id) in LANGS.iter().filter(|(l, _)| *l != "ua") {
        if let Some(m) = a.map(lang) {
            out.extend(block(lang, *id, m));
        }
    }
    out
}

/// Texts of an object `{ua: {…}, ru: {…}}`.
pub fn by_lang(m: Option<&Map<String, Value>>) -> Vec<Text> {
    let Some(m) = m else { return Vec::new() };
    LANGS.iter().flat_map(|(lang, id)| m.get(*lang).and_then(Value::as_object).into_iter().flat_map(move |b| block(lang, *id, b))).collect()
}

/// Adds the warning about languages that are off: the store drops their texts.
pub async fn warn_lost(c: &Ctx, texts: &[Text], out: &mut Value) -> Result<()> {
    let codes: Vec<&str> = texts.iter().map(|t| t.lang).collect();
    if let Some(w) = c.admin().lost_languages(&codes).await? {
        out["languageWarning"] = json!(w);
    }
    Ok(())
}

/// Sets the address of a record. `base` is `names[name]` or `names[alias]`.
/// The store drops an address that comes without the node of the parent page.
pub async fn address(c: &Ctx, e: &mut Edit, base: &str, param: &str, wanted: &str, record: &str, parent_page: &str) -> Result<String> {
    let s = c.admin().slug(wanted, param, record, parent_page).await?;
    e.named("slug", format!("{base}[slug]"), s.slug.clone());
    e.named("address parent", format!("{base}[parent]"), s.parent);
    e.blind.push(format!("{base}[parent]"));
    Ok(s.slug)
}

/// The address of the record in a row of a list: a value like `/a/b/`.
pub fn row_path(row: &Value) -> Option<String> {
    let found = row.as_object()?.values().filter_map(Value::as_str).find(|v| v.len() > 2 && v.starts_with('/') && v.ends_with('/'));
    found.map(String::from)
}

/// Opens the page as a buyer does.
pub async fn storefront(c: &Ctx, slug: &str) -> Value {
    let slug = slug.trim_matches('/');
    if slug.is_empty() {
        return json!({ "url": null, "note": "The record has no address" });
    }
    let url = format!("{}/{slug}/", c.store().http.base());
    match c.admin().as_buyer(Req::get(url.clone())).await {
        Ok(Some(r)) => json!({ "url": url, "http": r.status }),
        Ok(None) => json!({ "url": url, "note": BROWSER_ONLY }),
        Err(e) => json!({ "url": url, "note": e.message }),
    }
}

/// Merges the arguments from `payloadFile` into the arguments of the call.
pub fn payload(a: &Args, op: &str) -> Result<Args> {
    let Some(path) = a.str("payloadFile") else { return Ok(a.clone()) };
    let file = std::path::Path::new(path);
    if !file.is_absolute() {
        return Err(bad_args("payloadFile is an absolute path"));
    }
    let size = std::fs::metadata(file).map_err(|e| bad_args(format!("Cannot read {path}: {e}")))?.len();
    if size > PAYLOAD_LIMIT {
        return Err(bad_args(format!("{path} has {size} bytes, the limit is {PAYLOAD_LIMIT}")));
    }
    let text = std::fs::read_to_string(file).map_err(|e| bad_args(format!("Cannot read {path}: {e}")))?;
    let Ok(Value::Object(more)) = serde_json::from_str::<Value>(&text) else {
        return Err(bad_args("payloadFile holds one JSON object"));
    };
    let params = super::find(op).map_or(&[][..], |o| o.params);
    Ok(Args(fit_object(params, "", merge(&a.0, more)?)?))
}

fn merge(call: &Map<String, Value>, file: Map<String, Value>) -> Result<Map<String, Value>> {
    let mut out = call.clone();
    out.remove("payloadFile");
    for (k, v) in file {
        if out.contains_key(&k) || matches!(k.as_str(), "id" | "dryRun" | "payloadFile") {
            return Err(bad_args(format!("«{k}» cannot be in payloadFile: give it in the call, one time")));
        }
        out.insert(k, v);
    }
    Ok(out)
}

/// For `verbose`: the full stored values of the changed fields.
pub fn full_values(form: &crate::admin::Form, edit: &Edit) -> Value {
    let names = edit.set.iter().map(|(n, _)| n).chain(edit.append.iter().chain(&edit.prepend).map(|(n, _)| n));
    let mut out = Map::new();
    for field in names {
        let short = edit.names.iter().find(|(f, _)| f == field).map_or(field, |(_, n)| n);
        if let Some(v) = form.show(field) {
            out.insert(short.clone(), json!(v));
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn texts_get_the_field_names_of_the_panel() {
        let t = top_and_blocks(&args(json!({"id":"5","title":"Доставка","h1":"H","ru":{"seoTitle":"С","text":"<p>x</p>"}})));
        let fields: Vec<String> = t.iter().map(|t| t.field("names")).collect();
        assert_eq!(fields, ["names[i18n][3][title]", "names[i18n][3][h1_title]", "names[i18n][1][text]", "names[i18n][1][seo_title]"]);
        assert!(t[2].is_body() && !t[3].is_body());
        assert_eq!(t[3].short_name(), "seo_title.ru");
        let m = json!({"en":{"seo_keywords":"a"},"ua":{"seoText":"b"}});
        let t = by_lang(m.as_object());
        assert_eq!((t[0].short_name().as_str(), t[1].short_name().as_str()), ("seo_text.ua", "seo_keywords.en"));
    }

    #[test]
    fn a_payload_does_not_repeat_the_call() {
        let call = args(json!({"id":"1","payloadFile":"/x","dryRun":false}));
        let ok = merge(&call.0, json!({"text":"long"}).as_object().unwrap().clone()).unwrap();
        assert_eq!(ok["text"], "long");
        assert!(!ok.contains_key("payloadFile"));
        assert!(merge(&call.0, json!({"dryRun":true}).as_object().unwrap().clone()).is_err());
    }
}
