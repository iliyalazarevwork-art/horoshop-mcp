//! The parameters of an operation, declared as data.
//!
//! One declaration gives three things: the JSON schema for the client, a short
//! signature for the search, and the check of the arguments before the call.

use crate::error::{Result, bad_args};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy)]
pub enum T {
    Str,
    Int,
    Num,
    Bool,
    /// A record id. The store gives numbers, some lists give text.
    Id,
    /// Any JSON value.
    Any,
    /// An object with free keys.
    Map,
    Enum(&'static [&'static str]),
    IntEnum(&'static [i64]),
    List(&'static T),
    /// One value or a list. A single value becomes a list with one item.
    Many(&'static T),
    Obj(&'static [Param]),
}

#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub name: &'static str,
    pub ty: T,
    pub req: bool,
    pub about: &'static str,
}

pub const fn req(name: &'static str, ty: T, about: &'static str) -> Param {
    Param { name, ty, req: true, about }
}

pub const fn opt(name: &'static str, ty: T, about: &'static str) -> Param {
    Param { name, ty, req: false, about }
}

/// Two lists of parameters as one: what several operations share stands in the code one time.
pub const fn join<const A: usize, const B: usize, const N: usize>(a: [Param; A], b: [Param; B]) -> [Param; N] {
    assert!(A + B == N);
    let mut out = [DRY; N];
    let mut i = 0;
    while i < N {
        out[i] = if i < A { a[i] } else { b[i - A] };
        i += 1;
    }
    out
}

/// Every write operation has this one.
pub const DRY: Param = opt("dryRun", T::Bool, "Default true: only show the plan. false writes to the store");

/// The languages of a store and their numbers in the field names.
pub const LANGS: &[(&str, u8)] = &[("ua", 3), ("ru", 1), ("en", 4), ("pl", 5), ("ro", 6)];
pub const LANG: T = T::Enum(&["ua", "ru", "en", "pl", "ro"]);

pub fn lang_index(lang: &str) -> Result<u8> {
    let l = if lang == "uk" { "ua" } else { lang };
    LANGS.iter().find(|(n, _)| *n == l).map(|(_, i)| *i).ok_or_else(|| bad_args(format!("Unknown language «{lang}». Use ua, ru, en, pl or ro")))
}

pub fn lang_name(index: u8) -> &'static str {
    LANGS.iter().find(|(_, i)| *i == index).map_or("?", |(n, _)| n)
}

impl T {
    pub fn schema(&self) -> Value {
        match self {
            T::Str => json!({"type":"string"}),
            T::Int => json!({"type":"integer"}),
            T::Num => json!({"type":"number"}),
            T::Bool => json!({"type":"boolean"}),
            T::Id => json!({"type":["integer","string"]}),
            T::Any => json!({}),
            T::Map => json!({"type":"object"}),
            T::Enum(v) => json!({"type":"string","enum":v}),
            T::IntEnum(v) => json!({"type":"integer","enum":v}),
            T::List(t) => json!({"type":"array","items":t.schema()}),
            T::Many(t) => json!({"anyOf":[t.schema(), {"type":"array","items":t.schema()}]}),
            T::Obj(p) => object_schema(p),
        }
    }

    /// `from: string`, `ids: int[]`, `kind: "a"|"b"`.
    pub fn sign(&self) -> String {
        match self {
            T::Str => "string".into(),
            T::Int => "int".into(),
            T::Num => "number".into(),
            T::Bool => "bool".into(),
            T::Id => "id".into(),
            T::Any => "any".into(),
            T::Map => "object".into(),
            T::Enum(v) => v.join("|"),
            T::IntEnum(v) => v.iter().map(i64::to_string).collect::<Vec<_>>().join("|"),
            T::List(t) => format!("[{}]", t.sign()),
            T::Many(t) => format!("{}|[{}]", t.sign(), t.sign()),
            T::Obj(p) => match one_kind(p) {
                Some(ty) => format!("{{{}: {ty}}}", p.iter().map(|x| x.name).collect::<Vec<_>>().join("|")),
                None => format!("{{{}}}", p.iter().map(sign_param).collect::<Vec<_>>().join(", ")),
            },
        }
    }

    /// Checks one value. Models send numbers as text and lists as JSON text, so
    /// the clear cases are repaired and only the unclear ones are errors.
    fn fit(&self, at: &str, v: Value) -> Result<Value> {
        let wrong = |v: &Value| bad_args(format!("{at}: expected {}, got {}", self.sign(), brief(v)));
        Ok(match (self, v) {
            (T::Any, v) => v,
            (T::Str, Value::String(s)) => Value::String(s),
            (T::Str, v @ (Value::Number(_) | Value::Bool(_))) => Value::String(v.to_string()),
            (T::Id, Value::Number(n)) => Value::String(n.to_string()),
            (T::Id, Value::String(s)) if !s.trim().is_empty() => Value::String(s.trim().into()),
            (T::Int, v) => match as_int(&v) {
                Some(n) => json!(n),
                None => return Err(wrong(&v)),
            },
            (T::Num, v @ Value::Number(_)) => v,
            (T::Num, Value::String(s)) => match s.trim().replace(',', ".").parse::<f64>() {
                Ok(n) if n.is_finite() => json!(n),
                _ => return Err(wrong(&Value::String(s))),
            },
            (T::Bool, v @ Value::Bool(_)) => v,
            (T::Bool, v) => match v.to_string().trim_matches('"').to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => json!(true),
                "false" | "0" | "no" => json!(false),
                _ => return Err(wrong(&v)),
            },
            (T::Enum(list), Value::String(s)) => match list.iter().find(|x| x.eq_ignore_ascii_case(s.trim())) {
                Some(x) => json!(x),
                // «uk» is the ISO name, the store says «ua».
                None if s == "uk" && list.contains(&"ua") => json!("ua"),
                None => return Err(wrong(&Value::String(s))),
            },
            (T::IntEnum(list), v) => match as_int(&v).filter(|n| list.contains(n)) {
                Some(n) => json!(n),
                None => return Err(wrong(&v)),
            },
            (T::List(t), v) => {
                let items = match unpack(v) {
                    Value::Array(a) => a,
                    v @ (Value::String(_) | Value::Number(_)) => vec![v],
                    v => return Err(wrong(&v)),
                };
                fit_all(t, at, items)?
            }
            (T::Many(t), v) => match unpack(v) {
                Value::Array(a) => fit_all(t, at, a)?,
                v => Value::Array(vec![t.fit(at, v)?]),
            },
            (T::Map, v) => match unpack(v) {
                Value::Object(m) => Value::Object(m),
                v => return Err(wrong(&v)),
            },
            (T::Obj(p), v) => match unpack(v) {
                Value::Object(m) => Value::Object(fit_object(p, at, m)?),
                v => return Err(wrong(&v)),
            },
            (_, v) => return Err(wrong(&v)),
        })
    }
}

fn fit_all(t: &T, at: &str, items: Vec<Value>) -> Result<Value> {
    items.into_iter().enumerate().map(|(i, v)| t.fit(&format!("{at}[{i}]"), v)).collect::<Result<Vec<_>>>().map(Value::Array)
}

/// `"[1,2]"` → `[1,2]`.
fn unpack(v: Value) -> Value {
    match &v {
        Value::String(s) if s.trim_start().starts_with(['[', '{']) => serde_json::from_str(s).unwrap_or(v),
        _ => v,
    }
}

fn as_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

fn brief(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 60 { format!("{}…", s.chars().take(60).collect::<String>()) } else { s }
}

/// The type that all fields share, like the texts by language. Then the signature says it one time.
fn one_kind(p: &[Param]) -> Option<String> {
    let first = p.first().filter(|_| p.len() > 2)?.ty.sign();
    p.iter().all(|x| !x.req && x.ty.sign() == first).then_some(first)
}

fn sign_param(p: &Param) -> String {
    format!("{}{}: {}", p.name, if p.req { "" } else { "?" }, p.ty.sign())
}

pub fn signature(params: &[Param]) -> String {
    params.iter().map(sign_param).collect::<Vec<_>>().join(", ")
}

pub fn object_schema(params: &[Param]) -> Value {
    let mut props = Map::new();
    for p in params {
        let mut s = p.ty.schema();
        if !p.about.is_empty() {
            s["description"] = json!(p.about);
        }
        props.insert(p.name.into(), s);
    }
    let req: Vec<&str> = params.iter().filter(|p| p.req).map(|p| p.name).collect();
    let mut out = json!({"type":"object","properties":props});
    if !req.is_empty() {
        out["required"] = json!(req);
    }
    out
}

/// Checks the arguments of one object: unknown names, missing ones, wrong types.
/// A silent drop of an unknown name would look like a success, so it is an error.
pub fn fit_object(params: &[Param], at: &str, args: Map<String, Value>) -> Result<Map<String, Value>> {
    let path = |n: &str| if at.is_empty() { n.to_string() } else { format!("{at}.{n}") };
    let mut out = Map::new();
    for (name, v) in args {
        let Some(p) = params.iter().find(|p| p.name == name).or_else(|| params.iter().find(|p| same_name(p.name, &name))) else {
            return Err(bad_args(format!("Unknown parameter «{}»", path(&name))).hint(format!("Parameters: {}", signature(params))));
        };
        if v.is_null() {
            continue;
        }
        out.insert(p.name.into(), p.ty.fit(&path(p.name), v)?);
    }
    if let Some(p) = params.iter().find(|p| p.req && !out.contains_key(p.name)) {
        return Err(bad_args(format!("«{}» is required", path(p.name))).hint(format!("Parameters: {}", signature(params))));
    }
    Ok(out)
}

/// `order_id`, `orderId` and `orderid` are the same name.
fn same_name(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| *c != '_' && *c != '-').flat_map(char::to_lowercase).collect::<String>();
    norm(a) == norm(b)
}

/// The checked arguments of one call.
#[derive(Debug, Clone, Default)]
pub struct Args(pub Map<String, Value>);

impl Args {
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.0.get(k)
    }

    pub fn has(&self, k: &str) -> bool {
        self.0.contains_key(k)
    }

    pub fn str(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(Value::as_str)
    }

    /// A required text or id. The schema check already saw it, so an absent one is a defect here.
    pub fn need(&self, k: &str) -> Result<&str> {
        self.str(k).ok_or_else(|| bad_args(format!("«{k}» is required")))
    }

    pub fn int(&self, k: &str) -> Option<i64> {
        self.0.get(k).and_then(Value::as_i64)
    }

    pub fn num(&self, k: &str) -> Option<f64> {
        self.0.get(k).and_then(Value::as_f64)
    }

    pub fn bool(&self, k: &str) -> Option<bool> {
        self.0.get(k).and_then(Value::as_bool)
    }

    /// True only when the caller says so.
    pub fn flag(&self, k: &str) -> bool {
        self.bool(k).unwrap_or(false)
    }

    pub fn list(&self, k: &str) -> &[Value] {
        self.0.get(k).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// A list of texts or ids.
    pub fn strs(&self, k: &str) -> Vec<String> {
        self.list(k).iter().map(text_of).collect()
    }

    pub fn obj(&self, k: &str) -> Option<Args> {
        self.0.get(k).and_then(Value::as_object).map(|m| Args(m.clone()))
    }

    pub fn map(&self, k: &str) -> Option<&Map<String, Value>> {
        self.0.get(k).and_then(Value::as_object)
    }

    /// True: show the plan only. The dispatcher always sets the value.
    pub fn dry(&self) -> bool {
        self.bool("dryRun").unwrap_or(true)
    }
}

/// A scalar as the store writes it in a form: `true` is «1».
pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &[Param] = &[
        req("orderId", T::Int, "Order number"),
        opt("ids", T::Many(&T::Id), ""),
        opt("lang", LANG, ""),
        opt("dryRun", T::Bool, ""),
        opt("items", T::List(&T::Obj(&[req("a", T::Str, ""), opt("n", T::Num, "")])), ""),
    ];

    fn fit(v: Value) -> Result<Value> {
        fit_object(P, "", v.as_object().unwrap().clone()).map(Value::Object)
    }

    #[test]
    fn clear_mistakes_of_a_model_are_repaired() {
        let v = fit(json!({"order_id":"12","ids":5,"lang":"uk","dryRun":"false","items":"[{\"a\":1,\"n\":\"2,5\"}]"})).unwrap();
        assert_eq!(v, json!({"orderId":12,"ids":["5"],"lang":"ua","dryRun":false,"items":[{"a":"1","n":2.5}]}));
    }

    #[test]
    fn unclear_mistakes_are_errors_that_name_the_place() {
        let m = |v| fit(v).unwrap_err().message;
        assert!(m(json!({"orderId":1,"oops":1})).contains("oops"));
        assert!(m(json!({})).contains("orderId"));
        assert!(m(json!({"orderId":"x"})).contains("expected int"));
        assert!(m(json!({"orderId":1,"items":[{"n":1}]})).contains("items[0].a"));
        assert!(m(json!({"orderId":1,"lang":"de"})).contains("ua|ru"));
    }

    #[test]
    fn the_schema_and_the_signature_say_the_same() {
        let s = object_schema(P);
        assert_eq!(s["required"], json!(["orderId"]));
        assert_eq!(s["properties"]["ids"]["anyOf"][1]["type"], "array");
        assert_eq!(signature(&P[..3]), "orderId: int, ids?: id|[id], lang?: ua|ru|en|pl|ro");
    }
}
