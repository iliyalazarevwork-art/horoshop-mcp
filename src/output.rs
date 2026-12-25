//! Makes an answer short enough for a model.
//!
//! `pick` keeps only the named fields. An answer over the limit loses the last
//! items of its longest lists, and it says how many items there were.

use serde_json::{Map, Value, json};

/// Keeps the fields that the paths name: `orders.order_id`, `products.title.ua`,
/// `*.id`. A list on the way is passed through: the path applies to each item.
pub fn pick(v: &Value, paths: &[String]) -> Value {
    let split: Vec<Vec<&str>> = paths.iter().map(|p| p.split('.').map(|s| s.trim_end_matches("[]")).filter(|s| !s.is_empty() && *s != "*").collect()).collect();
    pick_at(v, &split.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

fn pick_at(v: &Value, paths: &[&[&str]]) -> Value {
    if paths.iter().any(|p| p.is_empty()) {
        return v.clone();
    }
    match v {
        Value::Array(a) => Value::Array(a.iter().map(|x| pick_at(x, paths)).collect()),
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, x) in m {
                let rest: Vec<&[&str]> = paths.iter().filter(|p| p[0] == k).map(|p| &p[1..]).collect();
                if !rest.is_empty() {
                    out.insert(k.clone(), pick_at(x, &rest));
                }
            }
            // `id` for `{"orders":[{"id":1}]}`: when nothing matches at this level, look one level deeper.
            if out.is_empty() {
                for (k, x) in m.iter().filter(|(_, x)| x.is_array() || x.is_object()) {
                    let inner = pick_at(x, paths);
                    if !is_empty(&inner) {
                        out.insert(k.clone(), inner);
                    }
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Object(m) => m.is_empty(),
        Value::Array(a) => a.iter().all(is_empty),
        _ => true,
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
