//! Marketplace feeds: the files that Google, Rozetka, Hotline and others download.

use super::{Ctx, Op};
use crate::admin::edit::{Edit, Target};
use crate::admin::list::Query;
use crate::admin::urls::BROWSER_ONLY;
use crate::error::{Error, Result, bad_args, needs_confirm, not_found, rejected, unexpected};
use crate::net::Req;
use crate::op;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use futures_util::future::{join_all, try_join_all};
use serde_json::{Value, json};

const GROUP: &str = "feeds";
const HANDLER: u32 = 429;
const TABLE: &str = "h_marketplace_templates";
const ROOT: &str = "/marketplace-integration";
const ENABLED: &str = "names[enabled]";
const ALIAS: &str = "names[marketplace_alias]";
const TREE_SHOWN: usize = 200;

const FEED: &str = "Feed id, system name (rozetka-feed) or exact title";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_feed_list", "Marketplace feeds",
        "The feeds of the store: on or off, the public address of each, and whether an enabled one really answers with XML.",
        "фід фид маркетплейс rozetka hotline google merchant facebook kasta прайс вигрузка",
        [opt("probe", T::Bool, "Open the address of each enabled feed. Default true")], list),
    op!(Write "horoshop_admin_feed_set", "Switch a feed on or off",
        "Switches one feed on or off, or changes the secret part of its address. A new alias breaks the link that the marketplace has.",
        "увімкнути вимкнути включить выключить фід фид посилання алиас",
        [
            req("feed", T::Id, FEED), opt("enabled", T::Bool, "The file is open by its address"), opt("alias", T::Str, "4 or more of A-Z a-z 0-9 . _ -"),
            opt("confirm", T::Bool, "Needed to change an alias"), DRY,
        ], set),
    // Generation changes no data of the store, so the dry run is off by default here.
    op!(Write "horoshop_admin_feed_generate", "Generate a feed file",
        "Builds the XML file of an enabled feed now. The data of the store does not change.",
        "згенерувати оновити сгенерировать обновить фід фид xml",
        [req("feed", T::Id, FEED), opt("dryRun", T::Bool, "true: only show what will be generated")], generate),
    op!(Read "horoshop_admin_feed_params_get", "Feed values mapping",
        "How presence and condition of products go into one feed, and the values it knows. The feed must be enabled for some feeds.",
        "параметри наявність стан відповідність фід фид маппинг",
        [req("feed", T::Id, FEED)], params_get),
    op!(Write "horoshop_admin_feed_params_set", "Change the feed mapping",
        "Maps a value of the store to a value of the feed, removes a mapping, or sets the two switches of the feed.",
        "параметри наявність стан відповідність налаштувати фід фид маппинг",
        [
            req("feed", T::Id, FEED), req("action", T::Enum(&["map", "unmap", "flags"]), "map and unmap work with values, flags sets the switches"),
            opt("parameter", T::Id, "map, unmap: id of the feed value, from params_get"), opt("localValueId", T::Int, "Id of the value of the store"),
            opt("marketplaceValue", T::Str, "Instead of parameter: the value of the feed"),
            opt("multipleLang", T::Bool, "flags"), opt("useSharedPhotosGallery", T::Bool, "flags"), DRY,
        ], params_set),
    op!(Read "horoshop_admin_feed_categories_get", "Feed categories",
        "Categories of the store and their categories in an enabled feed.",
        "категорії категории відповідність маркетплейс фід фид",
        [req("feed", T::Id, FEED), opt("full", T::Bool, "The raw data of the panel, large")], categories_get),
];

#[derive(Debug, Clone, PartialEq)]
struct Feed {
    id: String,
    title: String,
    system_name: String,
    alias: String,
    enabled: bool,
}

impl Feed {
    fn url(&self, base: &str) -> Option<String> {
        (!self.alias.is_empty()).then(|| format!("{base}{}", self.path()))
    }

    fn path(&self) -> String {
        format!("{ROOT}/{}/{}", self.system_name, self.alias)
    }

    fn to_json(&self, base: &str) -> Value {
        json!({ "id": self.id, "title": self.title, "systemName": self.system_name, "enabled": self.enabled, "url": self.url(base) })
    }
}

fn target(id: &str) -> Target {
    Target::new(id, HANDLER, TABLE)
}

async fn read(c: &Ctx, id: &str) -> Result<Feed> {
    let f = c.admin().form(&target(id)).await?;
    let get = |n: &str| f.get(n).unwrap_or("").to_string();
    Ok(Feed { id: id.into(), title: get("names[title]"), system_name: get("names[system_name]"), alias: get(ALIAS), enabled: get(ENABLED) == "1" })
}

async fn feeds(c: &Ctx) -> Result<Vec<Feed>> {
    let rows = c.admin().list(&Query::all(HANDLER)).await?.rows;
    try_join_all(rows.iter().map(|r| read(c, &r.id))).await
}

/// The whole id, system name or title. A part of a title could pick the wrong feed.
fn pick_feed(all: &[Feed], wanted: &str) -> Result<Feed> {
    let w = wanted.trim().to_lowercase();
    let hits: Vec<&Feed> = all.iter().filter(|f| f.id == w || f.system_name.to_lowercase() == w || f.title.to_lowercase() == w).collect();
    match hits.as_slice() {
        [one] => Ok((*one).clone()),
        _ => {
            let names: Vec<String> = all.iter().map(|f| format!("{} {} («{}»)", f.id, f.system_name, f.title)).collect();
            Err(not_found(format!("No single feed is «{wanted}»")).hint(format!("Feeds: {}", names.join(", "))))
        }
    }
}

async fn feed(c: &Ctx, a: &Args) -> Result<Feed> {
    let wanted = a.need("feed")?;
    // An id opens its feed at once, a name needs the list.
    if wanted.bytes().all(|b| b.is_ascii_digit())
        && let Ok(f) = read(c, wanted).await
    {
        return Ok(f);
    }
    pick_feed(&feeds(c).await?, wanted)
}

/// What the public address gives now, as a marketplace sees it.
async fn probe(c: &Ctx, f: &Feed) -> Value {
    if f.alias.is_empty() {
        return json!({ "live": false, "why": "The feed has no alias, so it has no address" });
    }
    match c.admin().as_buyer(Req::get(f.path())).await {
        Ok(None) => json!({ "live": null, "why": BROWSER_ONLY }),
        Ok(Some(r)) => {
            let text = r.text();
            let live = r.ok() && r.header("content-type").is_some_and(|t| t.contains("xml"));
            let items = text.matches("<offer ").count() + text.matches("<item>").count();
            let mut out = json!({ "live": live, "http": r.status });
            if live {
                out["items"] = json!(items);
            }
            out
        }
        Err(e) => json!({ "live": false, "why": e.message }),
    }
}

async fn list(c: &Ctx, a: &Args) -> Result<Value> {
    let all = feeds(c).await?;
    let base = c.store().http.base();
    let look = a.bool("probe").unwrap_or(true);
    let ask = all.iter().map(|f| async move {
        let mut v = f.to_json(base);
        if f.enabled && look {
            v["now"] = probe(c, f).await;
        }
        v
    });
    Ok(json!({ "feeds": join_all(ask).await }))
}

fn good_alias(a: &str) -> bool {
    a.len() >= 4 && a.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    let (enabled, alias) = (a.bool("enabled"), a.str("alias").map(str::trim));
    if enabled.is_none() && alias.is_none() {
        return Err(bad_args("Pass enabled or alias"));
    }
    if alias.is_some_and(|x| !good_alias(x)) {
        return Err(bad_args("alias is 4 or more of A-Z a-z 0-9 . _ -"));
    }
    let f = feed(c, a).await?;
    let base = c.store().http.base().to_string();
    let new_alias = alias.filter(|x| *x != f.alias);
    if new_alias.is_some() && !a.flag("confirm") && !a.dry() {
        return Err(needs_confirm(format!("A new alias changes the address {}: pass confirm:true", f.url(&base).unwrap_or_default())));
    }
    let mut edit = Edit::default();
    if let Some(on) = enabled {
        edit.set(ENABLED, if on { "1" } else { "0" });
    }
    if let Some(x) = new_alias {
        edit.set(ALIAS, x);
    }
    let mut out = c.admin().edit(&target(&f.id), &edit, a.dry()).await?;
    out["feed"] = json!(f.system_name);
    let after = Feed { alias: new_alias.map_or(f.alias.clone(), String::from), enabled: enabled.unwrap_or(f.enabled), ..f.clone() };
    out["url"] = json!({ "before": f.url(&base), "after": after.url(&base) });
    if new_alias.is_some() && a.dry() && !a.flag("confirm") {
        out["blocked"] = json!(["A new alias changes the address: pass confirm:true"]);
    }
    Ok(out)
}

fn must_be_on(f: &Feed) -> Result<()> {
    if f.enabled {
        return Ok(());
    }
    Err(bad_args(format!("The feed {} is off", f.system_name)).hint("horoshop_admin_feed_set with enabled:true first"))
}

async fn generate(c: &Ctx, a: &Args) -> Result<Value> {
    let f = feed(c, a).await?;
    must_be_on(&f)?;
    if f.alias.is_empty() {
        return Err(bad_args(format!("The feed {} has no alias", f.system_name)).hint("horoshop_admin_feed_set with alias first"));
    }
    let base = c.store().http.base().to_string();
    if a.flag("dryRun") {
        return Ok(json!({ "dryRun": true, "feed": f.to_json(&base), "now": probe(c, &f).await }));
    }
    c.admin().warm_up().await?;
    let r = c.admin().send(Req::get_json(format!("{ROOT}/generate-feed/{}", f.system_name))).await?;
    let text = r.text().into_owned();
    let refused = serde_json::from_str::<Value>(&text).ok().filter(|v| v["status"].as_str().is_some_and(|s| s != "OK"));
    if !(200..300).contains(&r.status) || refused.is_some() {
        return Err(rejected(format!("The feed was not generated: HTTP {} {}", r.status, text.chars().take(200).collect::<String>())));
    }
    let now = probe(c, &f).await;
    Ok(json!({ "feed": f.system_name, "answer": crate::html::text(&text).chars().take(200).collect::<String>(), "url": f.url(&base), "now": now }))
}

/// The answer of `/marketplace-integration/*`: OK or the words of the panel.
async fn ask(c: &Ctx, req: Req, what: &str) -> Result<Value> {
    c.admin().warm_up().await?;
    let r = c.admin().ajax(req).await?;
    Ok(r.done(what).map_err(|e: Error| e.hint("Some screens exist only for an enabled feed"))?.response)
}

async fn params(c: &Ctx, f: &Feed) -> Result<Value> {
    ask(c, Req::get_json(format!("{ROOT}/params/{}", f.id)), "No mapping of this feed").await
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// The feed value that a value of the store goes to.
fn mapped<'a>(p: &'a Value, handler: &str, local: &str) -> Option<&'a Value> {
    let id = text_of(&p["correlation"][handler][local]["id"]);
    items(&p["marketplaceParams"]).find(|m| text_of(&m["id"]) == id)
}

fn feed_value(m: &Value) -> Value {
    json!({ "parameter": m["id"], "value": m["marketplace_value"], "description": m["value_description"] })
}

fn mapping_view(p: &Value) -> Value {
    let groups: Vec<Value> = items(&p["localValues"])
        .map(|g| {
            let h = text_of(&g["id"]);
            let values: Vec<Value> = items(&g["values"])
                .map(|v| json!({ "localValueId": v["id"], "title": v["title"], "goesTo": mapped(p, &h, &text_of(&v["id"])).map(feed_value) }))
                .collect();
            let choices: Vec<Value> = items(&p["marketplaceParams"]).filter(|m| text_of(&m["handler_id"]) == h).map(feed_value).collect();
            json!({ "title": g["title"], "values": values, "feedValues": choices })
        })
        .collect();
    let own = &p["marketplaceFeed"];
    json!({ "multipleLang": own["multipleLang"], "useSharedPhotosGallery": own["useSharedPhotosGallery"], "mapping": groups })
}

async fn params_get(c: &Ctx, a: &Args) -> Result<Value> {
    let f = feed(c, a).await?;
    let mut out = mapping_view(&params(c, &f).await?);
    out["feed"] = json!(f.system_name);
    Ok(out)
}

/// The handler (presence, condition) and the feed value of a `map` or `unmap`.
fn resolve(p: &Value, map: bool, parameter: Option<&str>, value: Option<&str>, local: &str) -> Result<(String, Value)> {
    let has_local = |h: &str| items(&p["localValues"]).any(|g| text_of(&g["id"]) == h && items(&g["values"]).any(|v| text_of(&v["id"]) == local));
    let named = |m: &&Value| parameter.is_some_and(|x| text_of(&m["id"]) == x) || value.is_some_and(|x| text_of(&m["marketplace_value"]) == x);
    let chosen: Vec<&Value> = if parameter.is_some() || value.is_some() {
        items(&p["marketplaceParams"]).filter(named).filter(|m| has_local(&text_of(&m["handler_id"]))).collect()
    } else if map {
        return Err(bad_args("map needs parameter or marketplaceValue"));
    } else {
        items(&p["localValues"]).filter_map(|g| mapped(p, &text_of(&g["id"]), local)).collect()
    };
    let wrong = |m: &str| bad_args(m).hint("Look at horoshop_admin_feed_params_get: a localValueId and a feed value of the same group");
    match chosen.as_slice() {
        [m] => {
            let h = text_of(&m["handler_id"]);
            // unmap removes what is there now, whatever value named the group.
            let current = if map { (*m).clone() } else { mapped(p, &h, local).cloned().ok_or_else(|| wrong("This value of the store has no mapping"))? };
            Ok((h, current))
        }
        [] => Err(wrong("No such feed value for this localValueId")),
        _ => Err(wrong("Two groups have this localValueId: say which with parameter")),
    }
}

async fn params_set(c: &Ctx, a: &Args) -> Result<Value> {
    let action = a.need("action")?;
    let f = feed(c, a).await?;
    let before = params(c, &f).await?;
    let mut out = json!({ "feed": f.system_name, "action": action });
    let number = |v: &str| v.parse::<i64>().map(Value::from).unwrap_or_else(|_| json!(v));
    if action == "flags" {
        let flags: Vec<(&str, &str, bool)> = [("multipleLang", "setMultipleLang"), ("useSharedPhotosGallery", "setUseSharedPhotosGallery")]
            .into_iter()
            .filter_map(|(name, call)| a.bool(name).map(|v| (name, call, v)))
            .collect();
        if flags.is_empty() {
            return Err(bad_args("flags needs multipleLang or useSharedPhotosGallery"));
        }
        let was = |p: &Value, n: &str| p["marketplaceFeed"][n] == json!(true) || text_of(&p["marketplaceFeed"][n]) == "1";
        out["changes"] = json!(flags.iter().map(|(n, _, v)| json!({ "field": n, "from": was(&before, n), "to": v })).collect::<Vec<_>>());
        if a.dry() {
            out["dryRun"] = json!(true);
            return Ok(out);
        }
        for (name, call, v) in &flags {
            if was(&before, name) == *v {
                continue;
            }
            let mut body = json!({ "feedId": number(&f.id) });
            body[*name] = json!(i32::from(*v));
            ask(c, Req::post_json(format!("{ROOT}/params/{call}"), &body), "The switch was not saved").await?;
        }
        let after = params(c, &f).await?;
        let kept: Vec<&str> = flags.iter().filter(|(n, _, v)| was(&after, n) != *v).map(|(n, _, _)| *n).collect();
        out["saved"] = json!(kept.is_empty());
        if !kept.is_empty() {
            out["notSaved"] = json!(kept);
        }
        return Ok(out);
    }
    let local = a.int("localValueId").ok_or_else(|| bad_args("map and unmap need localValueId"))?.to_string();
    let map = action == "map";
    let (handler, value) = resolve(&before, map, a.str("parameter"), a.str("marketplaceValue"), &local)?;
    out["localValueId"] = number(&local);
    out["from"] = json!(mapped(&before, &handler, &local).map(feed_value));
    out["to"] = if map { feed_value(&value) } else { Value::Null };
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    let call = if map { "updateParam" } else { "removeParam" };
    let body = json!({ "marketplaceParam": value["id"], "localId": number(&local) });
    ask(c, Req::post_json(format!("{ROOT}/params/{call}"), &body), "The mapping was not saved").await?;
    let after = params(c, &f).await?;
    let now = mapped(&after, &handler, &local).map(|m| text_of(&m["id"]));
    let wanted = map.then(|| text_of(&value["id"]));
    if now != wanted {
        return Err(unexpected("The panel accepted the call, but the mapping is not the wanted one").hint("Read horoshop_admin_feed_params_get"));
    }
    out["saved"] = json!(true);
    Ok(out)
}

async fn categories_get(c: &Ctx, a: &Args) -> Result<Value> {
    let f = feed(c, a).await?;
    must_be_on(&f)?;
    let data = ask(c, Req::post_json(format!("{ROOT}/init/getStartData"), &json!({ "marketplaceName": f.system_name })), "No categories of this feed").await?;
    if a.flag("full") {
        return Ok(data);
    }
    let mut local = Vec::new();
    walk(&data["localCategoriesTree"], "", &mut local);
    let mut out = json!({ "feed": f.system_name, "storeCategories": local.len(), "categories": local.iter().take(TREE_SHOWN).collect::<Vec<_>>() });
    out["mapped"] = if data["jsonConfigs"].is_null() { json!([]) } else { data["jsonConfigs"].clone() };
    out["feedCategories"] = json!(count(&data["jsonMarketplaceCategoriesList"]));
    Ok(out)
}

fn count(v: &Value) -> usize {
    let decoded = v.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
    let v = decoded.as_ref().unwrap_or(v);
    v.as_array().map(Vec::len).or_else(|| v.as_object().map(serde_json::Map::len)).unwrap_or(0)
}

/// The tree of the store as lines «Parent / Child».
fn walk(tree: &Value, parent: &str, out: &mut Vec<Value>) {
    let list: Vec<&Value> = match tree {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) if o.contains_key("id") => vec![tree],
        Value::Object(o) => o.values().collect(),
        _ => Vec::new(),
    };
    for node in list {
        let label = text_of(&node["label"]);
        let path = if parent.is_empty() { label } else { format!("{parent} / {label}") };
        out.push(json!({ "id": node["id"], "path": path }));
        walk(&node["children"], &path, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_of(id: &str, name: &str) -> Feed {
        Feed { id: id.into(), title: format!("{name} Feed"), system_name: name.into(), alias: "abcd".into(), enabled: true }
    }

    #[test]
    fn a_feed_is_picked_by_a_whole_name() {
        let all = [feed_of("1", "google-feed"), feed_of("2", "google-review-feed")];
        assert_eq!(pick_feed(&all, "google-feed").unwrap().id, "1");
        assert_eq!(pick_feed(&all, "2").unwrap().id, "2");
        assert!(pick_feed(&all, "google").is_err());
        assert_eq!(all[0].url("https://s").unwrap(), "https://s/marketplace-integration/google-feed/abcd");
        assert!(good_alias("a1._-") && !good_alias("ab") && !good_alias("ab/cd"));
    }

    fn mapping() -> Value {
        json!({
            "marketplaceParams": [{ "id": 8, "handler_id": 374, "marketplace_value": "in stock" }, { "id": 14, "handler_id": 428, "marketplace_value": "new" }],
            "localValues": [{ "id": 374, "values": [{ "id": 1 }] }, { "id": 428, "values": [{ "id": 1 }] }],
            "correlation": { "374": { "1": { "id": 8 } } },
        })
    }

    #[test]
    fn a_mapping_is_found_in_its_group() {
        let p = mapping();
        assert_eq!(resolve(&p, true, None, Some("new"), "1").unwrap().0, "428");
        assert_eq!(resolve(&p, false, None, None, "1").unwrap().1["id"], 8);
        assert!(resolve(&p, false, Some("14"), None, "1").is_err());
        assert!(resolve(&p, true, Some("8"), None, "9").is_err());
        assert!(resolve(&p, true, None, None, "1").is_err());
        assert_eq!(mapping_view(&p)["mapping"][0]["values"][0]["goesTo"]["value"], "in stock");
    }

    #[test]
    fn generation_runs_without_dry_run_and_the_other_writes_do_not() {
        let op = |n: &str| crate::ops::find(n).unwrap();
        assert!(op("feed_generate").has_dry_run() && !op("feed_generate").dry_by_default());
        assert!(op("feed_set").dry_by_default());
    }

    #[test]
    fn a_tree_becomes_paths() {
        let mut out = Vec::new();
        walk(&json!([{ "id": 1, "label": "A", "children": [{ "id": 2, "label": "B" }] }]), "", &mut out);
        assert_eq!(out[1]["path"], "A / B");
    }
}
