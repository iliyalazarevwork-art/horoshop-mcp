//! Operations about operations: search, call, batch.

use super::{Access, Ctx, Op, search};
use crate::access::State;
use crate::error::{Error, Kind, Result, bad_args};
use crate::hub::META;
use crate::op;
use crate::output;
use crate::schema::{Args, T, opt, req};
use futures_util::future::join_all;
use serde_json::{Map, Value, json};

const GROUP: &str = META;
const MAX_CALLS: usize = 50;
const MAX_EACH: usize = 500;

const CALL: &[crate::schema::Param] = &[
    opt("id", T::Str, "A name for the result. Default: the number from 0"),
    req("op", T::Str, "Operation"),
    opt("args", T::Map, "Its arguments. «$id.path» takes a value from an earlier result"),
    opt("each", T::Any, "A list or «$id.path»: runs the operation one time for each item. «$item» is the item"),
    opt("pick", T::List(&T::Str), "Fields to return"),
];

pub const OPS: &[Op] = &[
    op!(Read "horoshop_find", "Find an operation",
        "Finds operations of a Horoshop store by words in any language and gives their parameters. \
         Then run them with horoshop_call or horoshop_batch.",
        "знайти операцію найти операцию що вмієш что умеешь довідка помощь",
        [
            opt("query", T::Str, "What to do, in a few words. Empty: the list of groups"),
            opt("group", T::Str, "Only this group"), opt("limit", T::Int, "Default 8"),
        ], find),
    op!(Destructive "horoshop_call", "Run an operation",
        "Runs one operation. A write shows the plan first: repeat the call with dryRun:false to do it.",
        "виконати выполнить запустити запустить",
        [
            req("op", T::Str, "Name from horoshop_find"), opt("args", T::Map, "Arguments of the operation"),
            opt("pick", T::List(&T::Str), "Return only these fields, e.g. [\"orders.order_id\"]"), opt("store", T::Str, "Store, when there are several"),
        ], call),
    op!(Destructive "horoshop_batch", "Run several operations",
        "Runs several operations in one request. Reads run at the same time, writes run in order. \
         After an error the next writes do not run.",
        "пакет декілька несколько разом одразу паралельно",
        [
            req("calls", T::List(&T::Obj(CALL)), "Up to 50 operations"),
            opt("store", T::Str, "Store for all operations"),
            opt("return", T::List(&T::Str), "Return only the results with these ids"),
        ], batch),
];

async fn find(c: &Ctx, a: &Args) -> Result<Value> {
    let set = c.hub.tool_set();
    let allowed = |o: &Op| o.group != META && set.allows(o) && c.hub.state(o) > State::Closed;
    let query = a.str("query").unwrap_or("").trim();
    let group = a.str("group").map(str::trim).filter(|g| !g.is_empty());
    if query.is_empty() && group.is_none() {
        let mut groups: Map<String, Value> = Map::new();
        for o in super::all().filter(|o| allowed(o)) {
            let list = groups.entry(o.group).or_insert_with(|| json!([]));
            if let Some(l) = list.as_array_mut() {
                l.push(json!(o.name.trim_start_matches("horoshop_")));
            }
        }
        return Ok(json!({ "groups": groups }));
    }
    let limit = a.int("limit").unwrap_or(if query.is_empty() { 100 } else { 8 }).clamp(1, 200) as usize;
    let found = search::search_where(query, limit, |o| allowed(o) && group.is_none_or(|g| o.group == g));
    let ops: Vec<Value> = found
        .iter()
        .map(|o| {
            let notes: Map<String, Value> =
                o.params.iter().filter(|p| !p.about.is_empty() && p.name != "dryRun").map(|p| (p.name.to_string(), json!(p.about))).collect();
            let mut v = json!({ "op": o.signature(), "about": o.about, "access": access(o, c.hub.state(o)) });
            if !notes.is_empty() {
                v["params"] = Value::Object(notes);
            }
            v
        })
        .collect();
    Ok(json!({ "operations": ops }))
}

fn access(o: &Op, state: State) -> &'static str {
    match (o.access, state) {
        (Access::Read, _) => "read",
        (_, State::PlanOnly) => "only the plan",
        (_, State::Blind) => "write without a plan: dryRun:false",
        (Access::Write, _) => "write",
        (Access::Destructive, _) => "destructive",
        (Access::Delete, _) => "deletes",
    }
}

/// The meta operations cannot start each other: one level is enough and has no loops.
fn target(c: &Ctx, name: &str) -> Result<&'static Op> {
    let op = c.hub.op(name)?;
    if op.group == META && op.access != Access::Read {
        return Err(bad_args(format!("{} cannot run inside another call", op.name)));
    }
    Ok(op)
}

fn with_common(mut args: Map<String, Value>, store: Option<&str>, pick: Option<&Value>) -> Map<String, Value> {
    if let Some(s) = store {
        args.entry("store").or_insert_with(|| json!(s));
    }
    if let Some(p) = pick {
        args.insert("pick".into(), p.clone());
    }
    args
}

async fn call(c: &Ctx, a: &Args) -> Result<Value> {
    let op = target(c, a.need("op")?)?;
    let args = with_common(a.map("args").cloned().unwrap_or_default(), a.str("store"), a.get("pick"));
    // The future of a call contains the future of a call: the box ends the recursion.
    let run: futures_util::future::BoxFuture<'_, _> = Box::pin(c.hub.run(op, args, Some(c.op)));
    Ok(run.await?.value)
}

struct Step {
    id: String,
    op: Result<&'static Op>,
    args: Map<String, Value>,
    each: Option<Value>,
    writes: bool,
    refs: Vec<String>,
}

async fn batch(c: &Ctx, a: &Args) -> Result<Value> {
    let calls = a.list("calls");
    if calls.is_empty() || calls.len() > MAX_CALLS {
        return Err(bad_args(format!("calls has {} operations. The limit is 1–{MAX_CALLS}", calls.len())));
    }
    let mut steps = Vec::with_capacity(calls.len());
    for (i, call) in calls.iter().enumerate() {
        let id = call["id"].as_str().map_or_else(|| i.to_string(), String::from);
        if steps.iter().any(|s: &Step| s.id == id) {
            return Err(bad_args(format!("Two calls have the id «{id}»")));
        }
        let op = target(c, call["op"].as_str().unwrap_or(""));
        let args = with_common(call["args"].as_object().cloned().unwrap_or_default(), a.str("store"), call.get("pick"));
        let each = call.get("each").filter(|v| !v.is_null()).cloned();
        let mut refs = Vec::new();
        collect_refs(&json!([args, each]), &mut refs);
        for r in &refs {
            if r != "item" && !steps.iter().any(|s| &s.id == r) {
                return Err(bad_args(format!("«${r}» in the call «{id}» is not the id of an earlier call")));
            }
        }
        let writes = op.as_ref().is_ok_and(|o| o.access != Access::Read);
        steps.push(Step { id, op, args, each, writes, refs });
    }

    let mut results: Map<String, Value> = Map::new();
    let mut failed: Option<String> = None;
    let mut at = 0;
    while at < steps.len() {
        // A group is one write, or the reads in a row that do not need each other.
        let mut end = at + 1;
        if !steps[at].writes {
            while end < steps.len() && !steps[end].writes && !steps[end].refs.iter().any(|r| steps[at..end].iter().any(|s| &s.id == r)) {
                end += 1;
            }
        }
        let done = &results;
        let stop = failed.as_ref();
        let group = join_all(steps[at..end].iter().map(|s| async move {
            if let (true, Some(f)) = (s.writes, stop) {
                return Err(Error::new(Kind::Rejected, format!("Did not run: «{f}» failed before it")));
            }
            run_step(c, s, done).await
        }))
        .await;
        for (s, r) in steps[at..end].iter().zip(group) {
            let v = r.unwrap_or_else(|e| e.to_json());
            if v.get("error").is_some() && failed.is_none() {
                failed = Some(s.id.clone());
            }
            results.insert(s.id.clone(), v);
        }
        at = end;
    }
    if a.has("return") {
        let keep = a.strs("return");
        // An error is always worth its place.
        results.retain(|k, v| keep.contains(k) || v.get("error").is_some());
    }
    let mut out = json!({ "results": results });
    if let Some(f) = failed {
        out["firstError"] = json!(f);
    }
    Ok(out)
}

async fn run_step(c: &Ctx, s: &Step, done: &Map<String, Value>) -> Result<Value> {
    let op = s.op.clone()?;
    let one = |item: Option<Value>| async move {
        let args = fill(&Value::Object(s.args.clone()), done, item.as_ref())?;
        let args = args.as_object().cloned().unwrap_or_default();
        let run: futures_util::future::BoxFuture<'_, _> = Box::pin(c.hub.run(op, args, Some(c.op)));
        Ok::<_, Error>(run.await?.value)
    };
    let Some(each) = &s.each else { return one(None).await };
    let items = match fill(each, done, None)? {
        Value::Array(l) => l,
        Value::Object(m) => m.into_iter().map(|(_, v)| v).collect(),
        v => return Err(bad_args(format!("each is not a list: {}", output::short(&v.to_string(), 80)))),
    };
    if items.len() > MAX_EACH {
        return Err(bad_args(format!("each has {} items. The limit is {MAX_EACH}", items.len())));
    }
    let to_value = |r: Result<Value>| r.unwrap_or_else(|e| e.to_json());
    let mut out = Vec::with_capacity(items.len());
    if s.writes {
        for i in items {
            let v = to_value(one(Some(i)).await);
            let stop = v.get("error").is_some();
            out.push(v);
            if stop {
                break;
            }
        }
    } else {
        out = join_all(items.into_iter().map(|i| one(Some(i)))).await.into_iter().map(to_value).collect();
    }
    Ok(Value::Array(out))
}

/// `$id.path` → (`id`, `path`). `$$` at the start is a text with one `$`.
fn reference(s: &str) -> Option<(&str, &str)> {
    let r = s.strip_prefix('$')?;
    if r.starts_with('$') || r.is_empty() || r.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    Some(r.split_once('.').unwrap_or((r, "")))
}

fn collect_refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            if let Some((id, _)) = reference(s) {
                out.push(id.to_string());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_refs(x, out)),
        Value::Object(m) => m.values().for_each(|x| collect_refs(x, out)),
        _ => {}
    }
}

/// Puts the values of earlier results into the arguments.
fn fill(v: &Value, done: &Map<String, Value>, item: Option<&Value>) -> Result<Value> {
    Ok(match v {
        Value::String(s) => match reference(s) {
            Some((id, path)) => {
                let root = if id == "item" { item } else { done.get(id) };
                let root = root.ok_or_else(|| bad_args(format!("«{s}» has no value")))?;
                if let Some(e) = root.get("error").filter(|_| id != "item") {
                    return Err(bad_args(format!("«{s}» has no value: the call «{id}» failed: {}", e["message"].as_str().unwrap_or(""))));
                }
                walk(root, path).ok_or_else(|| bad_args(format!("«{s}» is not in the result of «{id}»")))?
            }
            None => json!(s.strip_prefix("$$").map_or_else(|| s.clone(), |r| format!("${r}"))),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| fill(x, done, item)).collect::<Result<_>>()?),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| Ok((k.clone(), fill(x, done, item)?))).collect::<Result<_>>()?),
        other => other.clone(),
    })
}

/// `orders.0.order_id` is one value, `orders.order_id` is the value of every order.
fn walk(v: &Value, path: &str) -> Option<Value> {
    let mut parts = path.split('.').filter(|p| !p.is_empty() && *p != "*");
    fn go<'a>(v: &Value, parts: &mut (impl Iterator<Item = &'a str> + Clone)) -> Option<Value> {
        let Some(p) = parts.next() else { return Some(v.clone()) };
        match v {
            Value::Object(m) => go(m.get(p)?, parts),
            Value::Array(a) => match p.parse::<usize>() {
                Ok(i) => go(a.get(i)?, parts),
                Err(_) => {
                    let rest: Vec<&str> = std::iter::once(p).chain(parts.clone()).collect();
                    Some(Value::Array(a.iter().filter_map(|x| go(x, &mut rest.iter().copied())).collect()))
                }
            },
            _ => None,
        }
    }
    go(v, &mut parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_takes_one_value_or_all_of_them() {
        let done = json!({"o":{"orders":[{"id":1,"p":[{"a":"x"},{"a":"y"}]},{"id":2,"p":[{"a":"z"}]}]}});
        let done = done.as_object().unwrap();
        let f = |s: &str| fill(&json!(s), done, Some(&json!({"id": 7})));
        assert_eq!(f("$o.orders.1.id").unwrap(), 2);
        assert_eq!(f("$o.orders.id").unwrap(), json!([1, 2]));
        assert_eq!(f("$o.orders.p.a").unwrap(), json!([["x", "y"], ["z"]]));
        assert_eq!(f("$item.id").unwrap(), 7);
        assert_eq!(f("$$5 знижка").unwrap(), "$5 знижка");
        assert_eq!(f("$ 5").unwrap(), "$ 5");
        assert!(f("$o.nothing").is_err());
    }

    #[tokio::test]
    async fn a_batch_keeps_the_order_and_stops_writes_after_an_error() {
        let h = crate::hub::tests::hub(r#"{"a":{"baseUrl":"http://127.0.0.1:9","token":"t"}}"#, |_| ());
        let run = |v: Value| {
            let h = h.clone();
            async move { h.call("batch", v.as_object().unwrap().clone()).await }
        };
        let r = run(json!({"calls":[{"id":"f","op":"find","args":{"query":"замовлення"}},{"id":"g","op":"find","args":{"query":"$f.operations.0.op"}}]}))
            .await
            .unwrap()
            .value;
        assert!(r["results"]["g"]["operations"][0]["op"].as_str().unwrap().starts_with("horoshop_orders_get("), "{r}");
        let e = run(json!({"calls":[{"op":"find","args":{"query":"$x.y"}}]})).await.unwrap_err();
        assert!(e.message.contains("$x"), "{e}");
        let e = run(json!({"calls":[{"op":"horoshop_batch","args":{}}]})).await.unwrap().value;
        assert!(e["results"]["0"]["error"]["message"].as_str().unwrap().contains("cannot run inside"), "{e}");
    }
}
