//! Makes an answer short enough for a model.
//!
//! `pick` keeps only the named fields. An answer over the limit loses the last
//! items of its longest lists, and it says how many items there were.

use serde_json::{Map, Value, json};

/// The answer of a change for an AI that may not read: what happened, without the data.
pub fn without_data(v: &Value) -> Value {
    const SAFE: &[&str] = &["id", "ids", "changeId", "orderId", "order_id", "status", "notSaved"];
    let mut out: Map<String, Value> = v
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| v.is_boolean() || (SAFE.contains(&k.as_str()) && !v.is_object()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    out.insert("hidden".into(), json!("This access only writes, so the data of the store is not here"));
    Value::Object(out)
}

/// Keeps the fields that the paths name: `orders.order_id`, `products.title.ua`,
/// `*.id`. A list on the way is passed through: the path applies to each item.
/// A name that is not at its level is looked for deeper: `order_id` finds
/// `orders.order_id`. A first name that is nowhere is a guess at the wrapper, and it
/// goes away: `product.price` finds `price`. The answer says which names do not
/// exist and which do.
pub fn pick(v: &Value, wanted: &[String]) -> Value {
    let mut names: Vec<Vec<&str>> =
        wanted.iter().map(|p| p.split('.').map(|s| s.trim_end_matches("[]")).filter(|s| !s.is_empty() && *s != "*").collect()).collect();
    loop {
        let paths: Vec<Path> = names.iter().enumerate().map(|(id, n)| Path { id, rest: n, loose: true }).collect();
        let mut p = Picker { found: vec![false; paths.len()], entered: vec![false; paths.len()], near: None };
        let out = p.at(v, &paths);
        let guesses: Vec<usize> = (0..names.len()).filter(|i| !p.found[*i] && !p.entered[*i] && names[*i].len() > 1).collect();
        if !guesses.is_empty() {
            for i in guesses {
                names[i].remove(0);
            }
            continue;
        }
        let lost: Vec<&String> = wanted.iter().zip(&p.found).filter(|(_, found)| !**found).map(|(w, _)| w).collect();
        let out = out.unwrap_or_else(|| json!({}));
        return match lost.is_empty() {
            true => out,
            false if has_no_records(v) => v.clone(),
            false => not_picked(out, &lost, p.near.or_else(|| first_names(v))),
        };
    }
}

/// One wanted field on its way down.
#[derive(Clone, Copy)]
struct Path<'a> {
    id: usize,
    rest: &'a [&'a str],
    /// The next name was not at the level above, so any level can have it.
    loose: bool,
}

struct Picker {
    found: Vec<bool>,
    /// The first name of the path is somewhere in the answer.
    entered: Vec<bool>,
    /// The names at the level where the first field got lost.
    near: Option<Vec<String>>,
}

impl Picker {
    fn at(&mut self, v: &Value, paths: &[Path]) -> Option<Value> {
        let (ends, more): (Vec<Path>, Vec<Path>) = paths.iter().partition(|p| p.rest.is_empty());
        if !ends.is_empty() {
            ends.iter().for_each(|p| self.found[p.id] = true);
            // The value goes out whole. The other paths only say whether they exist in it.
            self.at(v, &more);
            return Some(v.clone());
        }
        match v {
            Value::Object(m) => self.in_object(m, paths),
            Value::Array(a) if !a.is_empty() => {
                let items: Vec<Option<Value>> = a.iter().map(|x| self.at(x, paths)).collect();
                items.iter().any(Option::is_some).then(|| items.into_iter().map(|x| x.unwrap_or_else(|| json!({}))).collect())
            }
            // An empty list, or a text where the path wants one more level: that is the answer.
            end => {
                let exact: Vec<usize> = paths.iter().filter(|p| !p.loose).map(|p| p.id).collect();
                exact.iter().for_each(|id| self.found[*id] = true);
                (!exact.is_empty()).then(|| end.clone())
            }
        }
    }

    fn in_object(&mut self, m: &Map<String, Value>, paths: &[Path]) -> Option<Value> {
        let here = |p: &Path| m.contains_key(p.rest[0]);
        let level = paths.iter().any(here);
        paths.iter().filter(|p| here(p)).for_each(|p| self.entered[p.id] = true);
        if self.near.is_none() && paths.iter().any(|p| !here(p) && (level || !p.loose)) {
            self.near = Some(m.keys().cloned().collect());
        }
        let mut out = Map::new();
        for (k, x) in m {
            let deeper = x.is_object() || x.is_array();
            let next: Vec<Path> = paths
                .iter()
                .filter_map(|p| match p.rest[0] == k {
                    true => Some(Path { rest: &p.rest[1..], loose: false, ..*p }),
                    false => (deeper && !here(p)).then_some(Path { loose: true, ..*p }),
                })
                .collect();
            if let Some(found) = (!next.is_empty()).then(|| self.at(x, &next)).flatten() {
                out.insert(k.clone(), found);
            }
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }
}

/// True for `{"total":0,"rows":[]}`: no record, so nobody can say which fields exist.
fn has_no_records(v: &Value) -> bool {
    let lists = || v.as_object().into_iter().flat_map(|m| m.values()).filter_map(Value::as_array);
    lists().next().is_some() && lists().all(Vec::is_empty)
}

/// The names of the first record in the answer. An answer with more names than the
/// records of its lists is a record itself: a product has a list of stickers.
fn first_names(v: &Value) -> Option<Vec<String>> {
    let m = v.as_object()?;
    let record = m.values().filter_map(Value::as_array).find_map(|a| a.first()?.as_object()).filter(|r| r.len() >= m.len());
    Some(record.unwrap_or(m).keys().cloned().collect())
}

fn not_picked(out: Value, fields: &[&String], names: Option<Vec<String>>) -> Value {
    const MOST: usize = 80;
    let mut names = names.unwrap_or_default();
    names.truncate(MOST);
    let mut out = if out.is_object() { out } else { json!({ "items": out }) };
    out["pickNotFound"] = json!({ "fields": fields, "available": names });
    out
}

/// `899.0` → `899`. A price that went through a calculation is still a whole number.
pub fn whole_numbers(v: &mut Value) {
    const EXACT: f64 = 9e15;
    match v {
        Value::Number(n) if n.is_f64() => {
            if let Some(f) = n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < EXACT) {
                *v = json!(f as i64);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(whole_numbers),
        Value::Object(m) => m.values_mut().for_each(whole_numbers),
        _ => {}
    }
}

/// Takes the empty fields out of a record, at any depth.
pub fn drop_empty(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.values_mut().for_each(drop_empty);
            m.retain(|_, x| !says_nothing(x));
        }
        Value::Array(a) => a.iter_mut().for_each(drop_empty),
        _ => {}
    }
}

/// `{"id":0}` is a choice that nobody made. A zero, a false and a «0» are values.
fn says_nothing(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(m) => m.is_empty() || (m.len() == 1 && m.get("id").is_some_and(|id| id == 0)),
        _ => false,
    }
}

/// The text for the model. `limit` is in bytes.
pub fn render(v: &Value, limit: usize) -> String {
    let text = v.to_string();
    if text.len() <= limit {
        return text;
    }
    let mut v = v.clone();
    let mut cut: Vec<(String, usize, usize)> = Vec::new();
    // Every step halves the longest list. The number of steps is small: a list of
    // 5000 items needs 12 of them.
    for _ in 0..64 {
        let size = v.to_string().len();
        if size + 220 + cut.len() * 90 <= limit {
            break;
        }
        let Some((path, len)) = longest(&v) else { break };
        let ratio = (limit as f64 * 0.85 / size as f64).clamp(0.05, 0.9);
        let keep = ((len as f64 * ratio) as usize).clamp(1, len - 1);
        if let Some(Value::Array(a)) = v.pointer_mut(&path) {
            a.truncate(keep);
        }
        match cut.iter_mut().find(|(p, _, _)| *p == path) {
            Some(c) => c.1 = keep,
            None => cut.push((path, keep, len)),
        }
    }
    if v.to_string().len() > limit {
        shorten_texts(&mut v, 600);
    }
    if v.to_string().len() > limit {
        let head: String = v.to_string().chars().take(limit / 4).collect();
        v = json!({ "preview": head });
    }
    let lists: Vec<Value> = cut.iter().map(|(p, shown, total)| json!({"list": if p.is_empty() { "/" } else { p }, "shown": shown, "total": total})).collect();
    let note =
        json!({ "bytes": text.len(), "limit": limit, "lists": lists, "how": "Narrow the call: pick, limit, offset, search. allowLarge:true returns all" });
    match &mut v {
        Value::Object(m) => {
            m.insert("truncated".into(), note);
        }
        other => *other = json!({ "items": other.take(), "truncated": note }),
    }
    v.to_string()
}

/// The list with the most bytes among the lists with two items or more.
fn longest(v: &Value) -> Option<(String, usize)> {
    fn walk(v: &Value, path: &mut String, best: &mut Option<(String, usize, usize)>) {
        match v {
            Value::Array(a) => {
                let size = v.to_string().len();
                if a.len() > 1 && best.as_ref().is_none_or(|b| size > b.2) {
                    *best = Some((path.clone(), a.len(), size));
                }
                // The items of a long list go away together with the list. Only a
                // short one can hide a longer list inside.
                if a.len() <= 3 {
                    for (i, x) in a.iter().enumerate() {
                        let n = path.len();
                        path.push_str(&format!("/{i}"));
                        walk(x, path, best);
                        path.truncate(n);
                    }
                }
            }
            Value::Object(m) => {
                for (k, x) in m {
                    let n = path.len();
                    path.push('/');
                    path.push_str(&k.replace('~', "~0").replace('/', "~1"));
                    walk(x, path, best);
                    path.truncate(n);
                }
            }
            _ => {}
        }
    }
    let mut best = None;
    walk(v, &mut String::new(), &mut best);
    best.map(|(p, n, _)| (p, n))
}

fn shorten_texts(v: &mut Value, max: usize) {
    match v {
        Value::String(s) if s.chars().count() > max => *s = short(s, max),
        Value::Array(a) => a.iter_mut().for_each(|x| shorten_texts(x, max)),
        Value::Object(m) => m.values_mut().for_each(|x| shorten_texts(x, max)),
        _ => {}
    }
}

/// The start and the end of a long text with its length between them.
pub fn short(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max * 2 / 3).collect();
    let tail: String = s.chars().skip(n - max / 4).collect();
    format!("{head} …[{n} characters]… {tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_goes_through_lists_and_finds_a_level() {
        let v = json!({"orders":[{"id":1,"a":{"x":1,"y":2},"b":3},{"id":2,"a":{"x":5}}],"total":2});
        assert_eq!(pick(&v, &["orders.id".into(), "orders.a.x".into()]), json!({"orders":[{"id":1,"a":{"x":1}},{"id":2,"a":{"x":5}}]}));
        assert_eq!(pick(&v, &["id".into()]), json!({"orders":[{"id":1},{"id":2}]}));
        assert_eq!(pick(&v, &["orders[].b".into(), "total".into()]), json!({"orders":[{"b":3},{}],"total":2}));
        assert_eq!(pick(&v, &["total".into(), "id".into()]), json!({"orders":[{"id":1},{"id":2}],"total":2}));
        assert_eq!(pick(&v, &["orders.a".into(), "orders.a.x".into()])["orders"][0], json!({"a":{"x":1,"y":2}}));
    }

    #[test]
    fn a_wrong_name_in_pick_comes_back_with_the_right_ones() {
        let v = json!({"orders":[{"order_id":1,"stat_status":2,"products":[{"article":"A"}]}],"nextOffset":1});
        let names = json!(["order_id", "stat_status", "products"]);
        let got = pick(&v, &["orders.order_id".into(), "orders.status".into()]);
        assert_eq!(got, json!({"orders":[{"order_id":1}],"pickNotFound":{"fields":["orders.status"],"available":names}}));
        assert_eq!(pick(&v, &["status".into()]), json!({"pickNotFound":{"fields":["status"],"available":names}}));
        assert_eq!(pick(&v, &["orders.products.sku".into()])["pickNotFound"]["available"], json!(["article"]));
    }

    #[test]
    fn a_guessed_wrapper_in_pick_does_no_harm() {
        let product = json!({"article":"A","price":5,"title":{"ua":"T"},"icons":[{"id":1,"value":"Хіт"}]});
        assert_eq!(pick(&product, &["product.article".into(), "product.title.ua".into()]), json!({"article":"A","title":{"ua":"T"}}));
        let got = pick(&product, &["product.price".into(), "product.colour".into()]);
        assert_eq!(got, json!({"price":5,"pickNotFound":{"fields":["product.colour"],"available":["article","price","title","icons"]}}));
        let orders = json!({"orders":[{"order_id":1}]});
        assert_eq!(pick(&orders, &["response.orders.order_id".into()]), orders);
    }

    #[test]
    fn a_whole_number_has_no_point() {
        let mut v = json!({"from":899.0,"to":[950.5,-7.0],"big":1e300,"n":3});
        whole_numbers(&mut v);
        assert_eq!(v.to_string(), r#"{"from":899,"to":[950.5,-7],"big":1e+300,"n":3}"#);
    }

    #[test]
    fn an_answer_without_records_blames_no_name() {
        let none = json!({"total":0,"rows":[]});
        assert_eq!(pick(&none, &["title".into()]), none);
        assert_eq!(pick(&none, &["product.title".into()]), none);
        assert_eq!(pick(&none, &["rows.title".into()]), json!({"rows":[]}));
        // An empty list or an empty text of a real field is an answer.
        let v = json!({"orders":[{"id":1,"tags":[],"note":"","type":null}]});
        assert_eq!(
            pick(&v, &["orders.tags.id".into(), "orders.note".into(), "orders.type.title".into()]),
            json!({"orders":[{"tags":[],"note":"","type":null}]})
        );
    }

    #[test]
    fn a_lean_record_has_no_empty_fields() {
        let mut v = json!({"article":"A","quantity":0,"shown":false,"gift":"0","title":{"ua":"T","ru":""},"seo":{"ua":""},
            "tax":{"id":0,"value":null},"icons":[],"comment":"","lines":[{"a":null},{"a":1}]});
        drop_empty(&mut v);
        assert_eq!(v, json!({"article":"A","quantity":0,"shown":false,"gift":"0","title":{"ua":"T"},"lines":[{},{"a":1}]}));
    }

    #[test]
    fn a_long_answer_is_cut_and_says_the_total() {
        let rows: Vec<Value> = (0..5000).map(|i| json!({"id": i, "title": "Кава в зернах 1 кг"})).collect();
        let text = render(&json!({"products": rows, "status":"OK"}), 10_000);
        assert!(text.len() <= 10_000, "{}", text.len());
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["truncated"]["lists"][0]["total"], 5000);
        assert_eq!(v["products"].as_array().unwrap().len(), v["truncated"]["lists"][0]["shown"].as_u64().unwrap() as usize);
        assert!(v["products"].as_array().unwrap().len() > 60);
    }

    #[test]
    fn one_giant_text_does_not_break_the_limit() {
        let text = render(&json!({"css": "x".repeat(100_000)}), 5_000);
        assert!(text.len() <= 5_000 && text.contains("100000 characters"));
        let v = json!({"a": 1});
        assert_eq!(render(&v, 1000), v.to_string());
    }
}
