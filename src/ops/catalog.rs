//! Products, categories, stickers and product sets through the public API.

use super::orders::will_send;
use super::shop::import_report;
use super::{Ctx, Op};
use crate::access::{Level, Section};
use crate::error::{Kind, Result, bad_args, not_found};
use crate::op;
use crate::output::short;
use crate::schema::{Args, DRY, LANGS, Param, T, opt, req, text_of};
use futures_util::stream::{self, StreamExt, TryStreamExt};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const GROUP: &str = "catalog";

/// The store gives at most this many products in one answer, also when asked for more.
const PAGE: i64 = 500;
/// Exports run in parallel, but the store counts requests for one hour.
const PARALLEL: usize = 4;
/// HTML of these fields is 90 % of a full export.
const HEAVY: &[&str] = &["description", "marketplace_description"];
/// The fields with photos.
const GALLERIES: &[&str] = &["images", "gallery_common", "gallery_360", "gallery"];
/// The import gives these fields a shape of their own, so «was» has no direct comparison.
const STRUCTURE: &[&str] = &[
    "images", "gallery_common", "gallery_360", "gallery", "icons", "residues", "price_levels", "alt_parent", "bind_accessories", "bind_accessories_categories",
    "bind_gifts", "bind_gifts_categories", "wholesale_prices",
];

const EXPR: &[Param] = &[
    opt("parent", T::Str, "Category path: «Toys \\ Soft toys»"),
    opt("parentId", T::Many(&T::Int), "Category ids from horoshop_pages_export"),
    opt("article", T::Many(&T::Str), "Articles"),
    opt("displayInShowcase", T::IntEnum(&[0, 1]), "1: only products that buyers see"),
];

const EXPORT: &[Param] = &[
    opt("expr", T::Obj(EXPR), "Which products. Without it: all"),
    opt("offset", T::Int, ""),
    opt("limit", T::Int, "Default 100 with includedParams, 20 without. Up to 20000"),
    opt("includedParams", T::List(&T::Str), "Only these fields, e.g. article, title, price, presence, images, characteristics, parent, link"),
    opt("excludedParams", T::List(&T::Str), "Drop these fields"),
    opt("lite", T::Bool, "Default true: without description and marketplace_description"),
];

const SET: &[Param] = &[
    req("article", T::Str, "Article of the set. No product has it"),
    req("title", T::Any, "Text, or {ua, ru, …}"),
    req("products", T::List(&T::Str), "Articles of the products in the set, 2 or more"),
    opt("discountPercent", T::Num, "Discount from the sum of the prices"),
    opt("initialPrice", T::Num, "The price before the discount"),
    opt("discountedPrice", T::Num, "The price instead of a percent"),
    opt("currency", T::Str, "e.g. UAH"),
    opt("enabled", T::Bool, "Buyers see it"),
    opt("sortOrder", T::Int, ""),
];

pub const OPS: &[Op] = &[
    Op {
        params: EXPORT,
        ..op!(Read "horoshop_catalog_export", "Products",
            "Products of the store. Ask only for the fields that you need. `presence` is the availability, `quantity` is not. \
             `price` is the base price, `discount` is a percent. A characteristic is a text, or a text for each language.",
            "товари товары каталог ціни цены наявність наличие залишки артикул", [], export)
    },
    op!(Destructive "horoshop_catalog_import", "Create or change products",
        "Creates products or changes the ones with the same `article`. A new product needs `title` and `parent`, and it is hidden until \
         display_in_showcase:1 and presence. Characteristics are plain texts by the field names of the category template (horoshop_admin_template_schema). Icons go by title, not by id. \
         `quantity` does not change the stock: horoshop_admin_product_stock_set does. New photos delete the old ones of the product: \
         images.override:false keeps them.",
        "імпорт товарів импорт товаров створити товар создать змінити опис ціну додати",
        [
            opt("products", T::List(&T::Map), "e.g. {article, title:{ua,ru}, price, price_old, discount, currency, presence, parent|{id}, description, short_description, seo_title, seo_description, characteristics:{…}, images:{links:[…],override:false}, icons:[…]}"),
            opt("productsFile", T::Str, "Absolute path of a JSON file with a list of products, instead of `products`"),
            opt("verbose", T::Bool, "Add the whole log of the store"), DRY,
        ], import)
        // `import` asks for the right to delete by itself: the products can lie in a file.
        .need(|_| Level::WRITE_ONLY, Level::FULL),
    op!(Destructive "horoshop_catalog_process_images", "Attach uploaded photos",
        "Attaches photos that lie on the FTP in /content/import_images/. Names: <article>@<n>.jpg, <article>@gallery_common@<n>.jpg, <article>@gallery_360@<n>.jpg.",
        "фото ftp зображення изображения прив'язати", [opt("removePrevImages", T::Bool, "true deletes the old photos of these products, forever. Needs the access full"), DRY], process_images)
        .need(|a| if a.flag("removePrevImages") { Level::FULL } else { Level::WRITE_ONLY }, Level::FULL),
    op!(Read "horoshop_icons_export", "Stickers", "The stickers of products: id and title.", "стікери стикеры наліпки мітки иконки", [], "icons/export"),
    op!(Read "horoshop_pages_export", "Categories and pages", "The tree of categories and pages: id, parent, title.", "категорії категории розділи разделы дерево сторінки страницы",
        [opt("parent", T::Int, "Only the children of this page id")], "pages/export").touches(&[Section::Content]),
    op!(Write "horoshop_product_set_import", "Create or change product sets", "Creates sets «bought together» or changes the ones with the same `article`.",
        "комплекти комплекты набори наборы разом дешевше", [req("items", T::List(&T::Obj(SET)), "The sets"), DRY], sets_import),
    op!(Delete "horoshop_product_set_remove", "Delete product sets", "Deletes sets by their articles. Never touches products.",
        "видалити комплект удалить набор", [req("articles", T::List(&T::Str), "Articles of the sets"), DRY], sets_remove),
    op!(Read "horoshop_list_products", "Products (short form)", "The same as horoshop_catalog_export, with all parameters in one object.",
        "товари товары список", [opt("filters", T::Obj(EXPORT), "The same as in horoshop_catalog_export")], list_products),
    op!(Read "horoshop_get_product", "One product", "One product by its article, with every field.", "один товар за артикулом по артикулу", [req("product_id", T::Str, "Article")], get_product),
];

// ---------------------------------------------------------------- export

/// One field name of the export. People and models often say «char».
fn field(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "char" | "chars" | "characteristic" => "characteristics".into(),
        _ => name.trim().to_string(),
    }
}

/// Reads any number of products: pages of 500, several at the same time.
pub async fn products(c: &Ctx, base: Map<String, Value>, offset: i64, limit: i64) -> Result<Vec<Value>> {
    let page = |at: i64, n: i64| {
        let mut p = base.clone();
        async move {
            p.insert("offset".into(), json!(at));
            p.insert("limit".into(), json!(n));
            let v = c.api("catalog/export", Value::Object(p)).await?;
            Ok::<Vec<Value>, crate::error::Error>(v["products"].as_array().cloned().unwrap_or_default())
        }
    };
    let mut out = page(offset, limit.min(PAGE)).await?;
    if limit <= PAGE || (out.len() as i64) < PAGE {
        return Ok(out);
    }
    // The number of products is unknown, so pages go in groups until one is not full.
    let mut at = offset + PAGE;
    while at < offset + limit {
        let starts: Vec<i64> = (0..PARALLEL as i64).map(|i| at + i * PAGE).filter(|s| *s < offset + limit).collect();
        at += starts.len() as i64 * PAGE;
        let pages: Vec<Vec<Value>> = stream::iter(starts.into_iter().map(|s| page(s, PAGE.min(offset + limit - s)))).buffered(PARALLEL).try_collect().await?;
        let full = pages.iter().all(|p| p.len() as i64 == PAGE);
        out.extend(pages.into_iter().flatten());
        if !full {
            break;
        }
    }
    Ok(out)
}

fn selection(a: &Args) -> Value {
    let e = a.obj("expr").unwrap_or_default();
    let mut out = json!({});
    if let Some(ids) = e.get("parentId") {
        out["parent"] = json!({ "id": ids });
    } else if let Some(p) = e.get("parent") {
        out["parent"] = p.clone();
    }
    for (from, to) in [("article", "article"), ("displayInShowcase", "display_in_showcase")] {
        if let Some(v) = e.get(from) {
            out[to] = v.clone();
        }
    }
    out
}

async fn export(c: &Ctx, a: &Args) -> Result<Value> {
    let mut p = Map::new();
    let expr = selection(a);
    if expr.as_object().is_some_and(|m| !m.is_empty()) {
        p.insert("expr".into(), expr);
    }
    let included: Vec<String> = a.strs("includedParams").iter().map(|n| field(n)).collect();
    let mut excluded = a.strs("excludedParams");
    let lite = included.is_empty() && a.bool("lite") != Some(false);
    if lite {
        excluded.extend(HEAVY.iter().map(|h| h.to_string()));
    }
    if !included.is_empty() {
        p.insert("includedParams".into(), json!(included));
    }
    if !excluded.is_empty() {
        p.insert("excludedParams".into(), json!(excluded));
    }
    let limit = a.int("limit").unwrap_or(if included.is_empty() { 20 } else { 100 }).clamp(1, 20_000);
    let offset = a.int("offset").unwrap_or(0).max(0);
    let mut list = products(c, p, offset, limit).await?;
    list.iter_mut().for_each(tidy);
    if included.is_empty() {
        c.lean(&mut list);
    } else {
        // The store adds a dozen empty fields that nobody asked for.
        for p in list.iter_mut().filter_map(Value::as_object_mut) {
            p.retain(|k, _| k == "article" || included.iter().any(|f| f == k));
        }
    }
    Ok(page(list, &included, lite, offset, limit))
}

/// An empty field is not in the answer. So the answer names the fields that are missing for another reason.
fn page(list: Vec<Value>, included: &[String], lite: bool, offset: i64, limit: i64) -> Value {
    let count = list.len() as i64;
    let absent: Vec<&String> = included.iter().filter(|f| count > 0 && !list.iter().any(|p| p.get(f.as_str()).is_some())).collect();
    let mut out = json!({ "count": count });
    if count == limit {
        out["nextOffset"] = json!(offset + limit);
    }
    if !absent.is_empty() {
        out["notReturned"] = json!({ "fields": absent, "why": "No product has a value, or the store has no field with this name" });
    }
    if lite && count > 0 {
        out["leftOut"] = json!({ "fields": HEAVY, "why": "Long texts. They can be full in the store: lite:false brings them" });
    }
    out["products"] = Value::Array(list);
    out
}

async fn list_products(c: &Ctx, a: &Args) -> Result<Value> {
    export(c, &a.obj("filters").unwrap_or_default()).await
}

async fn get_product(c: &Ctx, a: &Args) -> Result<Value> {
    let article = a.need("product_id")?;
    let p = json!({ "expr": { "article": [article] } });
    let mut list = products(c, p.as_object().cloned().unwrap_or_default(), 0, 2).await?;
    if list.is_empty() {
        return Err(not_found(format!("There is no product with the article «{article}»"))
            .hint("The article for buyers can differ from the inner one. Search: horoshop_admin_list with entity products and search"));
    }
    list.truncate(1);
    list.iter_mut().for_each(tidy);
    c.lean(&mut list);
    Ok(list.swap_remove(0))
}

/// One characteristic comes in four shapes. Here it is a text, or a text for each
/// language when they differ. An empty one goes away.
fn plain(v: &Value) -> Option<Value> {
    match v {
        Value::Null => None,
        Value::String(s) => (!s.is_empty()).then(|| v.clone()),
        Value::Array(a) => {
            let list: Vec<Value> = a.iter().filter_map(plain).collect();
            match list.len() {
                0 => None,
                1 => list.into_iter().next(),
                _ => Some(Value::Array(list)),
            }
        }
        Value::Object(m) => {
            if let Some(inner) = m.get("value") {
                return plain(inner);
            }
            let full: Map<String, Value> = m.iter().filter(|(_, x)| x.as_str() != Some("") && !x.is_null()).map(|(k, x)| (k.clone(), x.clone())).collect();
            let first = full.values().next()?.clone();
            Some(if full.values().all(|x| *x == first) { first } else { Value::Object(full) })
        }
        _ => Some(v.clone()),
    }
}

fn tidy(p: &mut Value) {
    let Some(m) = p.get_mut("characteristics").and_then(Value::as_object_mut) else { return };
    *m = std::mem::take(m).into_iter().filter_map(|(k, v)| Some((k, plain(&v)?))).collect();
}

// ---------------------------------------------------------------- import

/// The import reads a characteristic only as a text or a list of texts. Any other
/// shape gets the answer «updated» and goes nowhere, so it is an error here.
fn characteristic(at: &str, v: &Value) -> Result<Value> {
    let one = |v: &Value| -> Result<Option<String>> {
        match plain(v) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(x @ (Value::Number(_) | Value::Bool(_))) => {
                // `{id: 5}` without a text lost its meaning on the way.
                if v.get("id").is_some() && v.get("value").is_none() {
                    return Err(bad_args(format!("{at}: the store takes the text of a value, not its id")));
                }
                Ok(Some(x.to_string()))
            }
            Some(Value::Object(m)) if m.contains_key("id") => Err(bad_args(format!("{at}: the store takes the text of a value, not its id"))),
            Some(_) => Err(bad_args(format!("{at}: one text for all languages"))
                .hint("Different translations belong to the dictionary: horoshop_admin_dictionary_value_set")),
        }
    };
    if v.is_null() || v == "" {
        return Ok(json!(""));
    }
    let list: Vec<String> = match v {
        Value::Array(a) => a.iter().map(&one).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect(),
        v => one(v)?.into_iter().collect(),
    };
    Ok(match list.len() {
        0 => json!(""),
        1 => json!(list[0]),
        _ => json!(list),
    })
}

fn load(a: &Args) -> Result<Vec<Map<String, Value>>> {
    let list = match (a.has("products"), a.str("productsFile")) {
        (true, None) => a.list("products").to_vec(),
        (false, Some(path)) => {
            if !std::path::Path::new(path).is_absolute() {
                return Err(bad_args("productsFile is an absolute path"));
            }
            let text = std::fs::read(path).map_err(|e| bad_args(format!("Cannot read {path}: {e}")))?;
            let v: Value = serde_json::from_slice(&text).map_err(|e| bad_args(format!("{path} is not JSON: {e}")))?;
            match v {
                Value::Array(l) => l,
                Value::Object(mut m) => m.remove("products").and_then(|p| p.as_array().cloned()).unwrap_or_default(),
                _ => Vec::new(),
            }
        }
        _ => return Err(bad_args("Pass `products` or `productsFile`, one of them")),
    };
    if list.is_empty() {
        return Err(bad_args("There are no products in the call"));
    }
    let mut seen = HashSet::new();
    list.into_iter()
        .enumerate()
        .map(|(i, p)| {
            let Value::Object(mut m) = p else { return Err(bad_args(format!("products[{i}] is not an object"))) };
            let article = m.get("article").map(text_of).unwrap_or_default().trim().to_string();
            if article.is_empty() {
                return Err(bad_args(format!("products[{i}] has no article")));
            }
            if !seen.insert(article.clone()) {
                return Err(bad_args(format!("The article «{article}» is in the call two times")));
            }
            m.insert("article".into(), json!(article));
            if let Some(ch) = m.get_mut("characteristics") {
                let Value::Object(fields) = ch else { return Err(bad_args(format!("{article}: characteristics is an object"))) };
                for (k, v) in fields.iter_mut() {
                    *v = characteristic(&format!("{article}: characteristics.{k}"), v)?;
                }
            }
            if m.get("icons").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| text_of(x).parse::<i64>().is_ok())) {
                return Err(bad_args(format!("{article}: icons are titles, not ids. An id becomes a new sticker with this number as its name"))
                    .hint("horoshop_icons_export shows the titles"));
            }
            Ok(m)
        })
        .collect()
}

fn is_lang(k: &str) -> bool {
    LANGS.iter().any(|(l, _)| *l == k)
}

fn languages_of(v: &Value) -> Option<&Map<String, Value>> {
    v.as_object().filter(|m| !m.is_empty() && m.keys().all(|k| is_lang(k)))
}

/// Shows an export value as the import writes it: `{id, value:{ua}}` is `{ua}`.
fn unwrap(v: &Value) -> &Value {
    match v.get("value") {
        Some(inner) if v.is_object() => unwrap(inner),
        _ => v,
    }
}

/// `1`, `"1"`, `1.0` and `true` are one value for the store.
fn canon(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => u8::from(*b).to_string(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |f| f.to_string()),
        Value::String(s) => match s.trim().parse::<f64>() {
            Ok(f) if f.is_finite() && !s.trim().starts_with('0') || s.trim() == "0" => f.to_string(),
            _ => s.split_whitespace().collect::<Vec<_>>().join(" "),
        },
        other => other.to_string(),
    }
}

fn equal(have: &Value, want: &Value) -> bool {
    let have = unwrap(have);
    if canon(have) == canon(want) {
        return true;
    }
    // A plain text goes to every language that is on.
    match languages_of(have) {
        Some(m) => m.values().any(|v| canon(v) == canon(want)) && m.values().all(|v| canon(v) == canon(want) || canon(v).is_empty()),
        None => false,
    }
}

fn show(v: &Value) -> Value {
    match unwrap(v) {
        Value::String(s) => json!(short(s, 160)),
        v @ (Value::Object(_) | Value::Array(_)) => {
            let s = v.to_string();
            if s.len() <= 300 { v.clone() } else { json!(short(&s, 160)) }
        }
        v => v.clone(),
    }
}

/// «Одяг / Футболки» and «Одяг\\Футболки» are one path. A short path means its last part.
fn same_path(have: &str, want: &str) -> bool {
    let parts = |s: &str| s.split(['/', '\\']).map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect::<Vec<_>>();
    let (have, want) = (parts(have), parts(want));
    !want.is_empty() && have.ends_with(&want)
}

/// The fields of one product that differ from the store.
fn differences(now: Option<&Value>, want: &Map<String, Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let null = Value::Null;
    let mut push = |field: String, from: &Value, to: &Value| {
        let mut c = json!({ "field": field });
        if now.is_some() {
            c["from"] = show(from);
        }
        c["to"] = show(to);
        out.push(c);
    };
    for (k, to) in want.iter().filter(|(k, _)| *k != "article") {
        let from = now.and_then(|n| n.get(k)).unwrap_or(&null);
        if STRUCTURE.contains(&k.as_str()) {
            push(k.clone(), from, to);
        } else if k == "characteristics" {
            for (n, v) in to.as_object().into_iter().flatten() {
                let have = from.get(n).and_then(plain).unwrap_or(Value::Null);
                if !equal(&have, v) {
                    push(format!("characteristics.{n}"), &have, v);
                }
            }
        } else if k == "parent" && (to.get("id").is_some() || to.is_number()) {
            let id = to.get("id").unwrap_or(to);
            if canon(from.get("id").unwrap_or(&null)) != canon(id) {
                push(k.clone(), from, to);
            }
        } else if k == "parent" {
            if !same_path(&text_of(unwrap(from)), &text_of(to)) {
                push(k.clone(), from, to);
            }
        } else if let Some(langs) = languages_of(to) {
            for (l, v) in langs {
                let have = match languages_of(unwrap(from)) {
                    Some(m) => m.get(l).unwrap_or(&null),
                    None => unwrap(from),
                };
                if canon(have) != canon(v) {
                    push(format!("{k}.{l}"), have, v);
                }
            }
        } else if !equal(from, to) {
            push(k.clone(), from, to);
        }
    }
    out
}

/// The current state of the products of a payload.
async fn current(c: &Ctx, want: &[Map<String, Value>]) -> Result<HashMap<String, Value>> {
    let articles: Vec<&str> = want.iter().filter_map(|p| p["article"].as_str()).collect();
    let skip: Vec<&&str> = HEAVY.iter().filter(|h| !want.iter().any(|p| p.contains_key(**h))).collect();
    let asked: Vec<Value> = articles.chunks(100).map(|part| json!({ "expr": { "article": part }, "excludedParams": skip })).collect();
    let parts = asked.into_iter().map(|p| products(c, p.as_object().cloned().unwrap_or_default(), 0, PAGE));
    let chunks: Vec<Vec<Value>> = stream::iter(parts).buffered(PARALLEL).try_collect().await?;
    Ok(chunks.into_iter().flatten().filter_map(|p| Some((p["article"].as_str()?.to_string(), p))).collect())
}

/// Compares the characteristics with the template of the category. A field of a
/// variant moves to its place next to the price. A name that the template does not
/// have gets a warning: the store drops it and still answers «updated».
async fn fit_to_template(c: &Ctx, want: &mut [Map<String, Value>], now: &HashMap<String, Value>) -> Vec<String> {
    let mut by_category: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, p) in want.iter().enumerate() {
        let Some(ch) = p.get("characteristics").and_then(Value::as_object) else { continue };
        let have = p["article"].as_str().and_then(|a| now.get(a));
        if ch.keys().all(|k| k == "title" || have.is_some_and(|n| n["characteristics"].get(k).is_some())) {
            continue;
        }
        let parent = have.and_then(|n| n["parent"].get("id")).or_else(|| p.get("parent").map(|x| x.get("id").unwrap_or(x)));
        if let Some(id) = parent.map(text_of).filter(|s| s.parse::<u32>().is_ok()) {
            by_category.entry(id).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    for (category, items) in by_category {
        let Ok(Some((template, title))) = c.admin().template_of(&category).await else { continue };
        let Ok(groups) = c.admin().template(&template).await else { continue };
        let names = |variant: bool| groups.iter().filter(|g| g.variant == variant).flat_map(|g| &g.fields).map(|f| f.name.clone()).collect::<Vec<_>>();
        let (own, of_variant) = (names(false), names(true));
        let mut bad = Vec::new();
        for i in items {
            let p = &mut want[i];
            let article = p["article"].as_str().unwrap_or("").to_string();
            let have = now.get(&article);
            let Some(Value::Object(ch)) = p.remove("characteristics") else { continue };
            let (moved, kept): (Map<_, _>, Map<_, _>) = ch.into_iter().partition(|(k, _)| of_variant.contains(k));
            bad.extend(
                kept.keys()
                    .filter(|k| *k != "title" && !own.contains(k) && have.is_none_or(|n| n["characteristics"].get(k.as_str()).is_none()))
                    .map(|k| format!("{article}: {k}")),
            );
            moved.into_iter().for_each(|(k, v)| {
                p.entry(k).or_insert(v);
            });
            if !kept.is_empty() {
                p.insert("characteristics".into(), Value::Object(kept));
            }
        }
        if !bad.is_empty() {
            out.push(format!(
                "The template «{title}» of the category {category} has no characteristics {}. The store drops them. It has: {}",
                bad.join(", "),
                own.join(", ")
            ));
        }
    }
    out
}

async fn warnings(c: &Ctx, want: &[Map<String, Value>], now: &HashMap<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    let with = |k: &str| want.iter().filter(|p| p.contains_key(k)).count();
    if with("quantity") > 0 {
        out.push(format!("`quantity` of {} products changes nothing. The stock: horoshop_admin_product_stock_set", with("quantity")));
    }
    let new: Vec<&Map<String, Value>> = want.iter().filter(|p| !now.contains_key(p["article"].as_str().unwrap_or(""))).collect();
    if new.iter().any(|p| !p.contains_key("title") || !p.contains_key("parent")) {
        out.push("A new product needs title and parent".into());
    }
    if new.iter().any(|p| !p.contains_key("display_in_showcase") || !p.contains_key("presence")) {
        out.push("A new product is hidden until display_in_showcase:1 and presence".into());
    }
    let langs: Vec<&str> = want.iter().flat_map(|p| p.values()).filter_map(languages_of).flat_map(|m| m.keys().map(String::as_str)).collect();
    // The checks below need the admin panel. Without it the import still works.
    if let Ok(Some(w)) = c.admin().lost_languages(&langs).await {
        out.push(w);
    }
    out
}

/// Splits the products into bodies that the store accepts.
fn chunks(list: &[Map<String, Value>], limit: usize) -> Vec<Vec<&Map<String, Value>>> {
    let mut out: Vec<Vec<&Map<String, Value>>> = Vec::new();
    let mut size = 0;
    for p in list {
        let n = json!(p).to_string().len() + 1;
        if out.is_empty() || size + n > limit {
            out.push(Vec::new());
            size = 0;
        }
        size += n;
        if let Some(last) = out.last_mut() {
            last.push(p);
        }
    }
    out
}

/// The galleries of a product that the import cleans first. The old photos stay only with
/// `override:false`: without it, and with the text «false», the store deletes them.
fn cleaned(product: &Value) -> impl Iterator<Item = &'static str> {
    GALLERIES.iter().copied().filter(|g| !product[*g].is_null() && !is_no(&product[*g]["override"]))
}

fn is_no(v: &Value) -> bool {
    *v == json!(false) || text_of(v) == "0"
}

/// True when the store can delete the photos that a product has now.
pub fn removes_photos(params: &Value) -> bool {
    let old = &params["removePrevImages"];
    (!old.is_null() && !is_no(old)) || params["products"].as_array().into_iter().flatten().any(|p| cleaned(p).next().is_some())
}

/// The products that lose the photos that they have now.
fn lose_photos<'a>(want: &'a [Map<String, Value>], now: &HashMap<String, Value>) -> Vec<&'a str> {
    let has = |v: &Value| v.as_array().is_some_and(|l| !l.is_empty()) || v.as_object().is_some_and(|m| !m.is_empty());
    let loses = |p: &&'a Map<String, Value>| {
        let have = now.get(p["article"].as_str().unwrap_or(""));
        have.is_some_and(|h| cleaned(&json!(p)).any(|g| has(&h[g])))
    };
    want.iter().filter(loses).filter_map(|p| p["article"].as_str()).collect()
}

async fn import(c: &Ctx, a: &Args) -> Result<Value> {
    let mut want = load(a)?;
    let now = current(c, &want).await?;
    let mut warnings = warnings(c, &want, &now).await;
    warnings.extend(fit_to_template(c, &mut want, &now).await);
    let lose = lose_photos(&want, &now);
    if !lose.is_empty() {
        let names = short(&lose.join(", "), 200);
        warnings.push(format!("The old photos of {} products go away forever: {names}. With images.override:false they stay", lose.len()));
    }
    let changes = |state: &HashMap<String, Value>| -> Vec<Value> {
        want.iter()
            .filter_map(|p| {
                let article = p["article"].as_str().unwrap_or("");
                let have = state.get(article);
                let diff = differences(have, p);
                let mut v = json!({ "article": article });
                if have.is_none() {
                    v["new"] = json!(true);
                }
                v["changes"] = json!(diff);
                (have.is_none() || !diff.is_empty()).then_some(v)
            })
            .collect()
    };
    let plan = changes(&now);
    let mut out = json!({ "dryRun": a.dry(), "products": want.len(), "changed": plan.len(), "new": want.len() - want.iter().filter(|p| now.contains_key(p["article"].as_str().unwrap_or(""))).count() });
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    if a.dry() {
        out["plan"] = json!(plan);
        return Ok(out);
    }
    if plan.is_empty() {
        out["note"] = json!("The products already have these values");
        return Ok(out);
    }
    if !lose.is_empty() {
        c.may(Level::DELETE, "Without images.override:false the old photos of a product go away forever")?;
    }

    let mut logs = Vec::new();
    for part in chunks(&want, c.hub.options.import_post_limit) {
        logs.push(send(c, &json!({ "products": part })).await?);
    }
    let log: Vec<Value> = logs.iter().flat_map(|l| l["log"].as_array().cloned().unwrap_or_default()).collect();
    let report = import_report(&json!({ "log": log }), "article");
    out["accepted"] = report["accepted"].clone();
    if let Some(p) = report.get("problems") {
        out["problems"] = p.clone();
    }
    if a.flag("verbose") {
        out["log"] = json!(log);
    }

    // The store says «updated» also for values that it dropped.
    let left: Vec<Value> = changes(&current(c, &want).await?)
        .into_iter()
        .filter_map(|mut p| {
            let open = p["changes"].as_array()?.iter().filter(|x| !STRUCTURE.contains(&x["field"].as_str().unwrap_or(""))).cloned().collect::<Vec<_>>();
            let gone = p.get("new").is_some();
            p["changes"] = json!(open);
            (gone || !open.is_empty()).then_some(p)
        })
        .collect();
    out["saved"] = json!(left.is_empty());
    if left.is_empty() {
        out["changes"] = json!(plan);
    } else {
        out["notSaved"] = json!(left);
    }
    Ok(out)
}

/// The import finds products by their articles, so a repeat after a broken connection is safe.
async fn send(c: &Ctx, body: &Value) -> Result<Value> {
    let mut wait = 300;
    loop {
        match c.api("catalog/import", body.clone()).await {
            Err(e) if e.kind == Kind::Network && wait <= 1200 => {
                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                wait *= 2;
            }
            r => return r,
        }
    }
}

// ---------------------------------------------------------------- the rest

async fn process_images(c: &Ctx, a: &Args) -> Result<Value> {
    let p = json!({ "removePrevImages": a.flag("removePrevImages") });
    if a.dry() {
        let mut out = will_send("catalog/processImages", &p);
        if a.flag("removePrevImages") {
            out["warning"] = json!("The old photos of these products go away forever");
        }
        return Ok(out);
    }
    c.api("catalog/processImages", p).await
}

async fn sets_import(c: &Ctx, a: &Args) -> Result<Value> {
    if let Some(s) = a.list("items").iter().find(|s| s["products"].as_array().is_none_or(|p| p.len() < 2)) {
        return Err(bad_args(format!("The set {} needs two products or more", s["article"])));
    }
    let p = json!({ "items": a.list("items") });
    if a.dry() {
        return Ok(will_send("productSet/import", &p));
    }
    Ok(import_report(&c.api("productSet/import", p).await?, "article"))
}

async fn sets_remove(c: &Ctx, a: &Args) -> Result<Value> {
    let p = json!({ "articles": a.strs("articles") });
    if a.dry() {
        return Ok(will_send("productSet/remove", &p));
    }
    Ok(import_report(&c.api("productSet/remove", p).await?, "article"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn characteristics_of_the_export_become_short() {
        let mut p = json!({"characteristics":{"a":{"id":1,"value":{"ua":"Червоний","ru":""}},"b":{"ua":""},"c":[{"ua":"x","ru":"x"},{"ua":"y","ru":"z"}],"d":"5","e":[]}});
        tidy(&mut p);
        assert_eq!(p["characteristics"], json!({"a":"Червоний","c":["x",{"ua":"y","ru":"z"}],"d":"5"}));
    }

    #[test]
    fn an_answer_names_the_long_texts_that_it_left_out() {
        let list = || vec![json!({ "article": "A" })];
        assert_eq!(page(list(), &[], true, 0, 20)["leftOut"]["fields"], json!(["description", "marketplace_description"]));
        assert!(page(list(), &[], false, 0, 20).get("leftOut").is_none());
        let asked = page(list(), &["description".to_string()], false, 0, 20);
        assert_eq!(asked["notReturned"]["fields"], json!(["description"]));
        assert!(asked.get("leftOut").is_none());
    }

    #[test]
    fn a_product_loses_its_old_photos_only_when_it_has_them_and_nothing_keeps_them() {
        let now = HashMap::from([
            ("HAS".to_string(), json!({ "article": "HAS", "images": ["https://x.ua/1.jpg"] })),
            ("EMPTY".to_string(), json!({ "article": "EMPTY", "images": [] })),
        ]);
        let lost = |article: &str, images: Value| {
            let product = json!({ "article": article, "images": images }).as_object().unwrap().clone();
            !lose_photos(&[product], &now).is_empty()
        };
        let links = json!(["https://x.ua/2.jpg"]);
        assert!(lost("HAS", json!({ "links": links })) && lost("HAS", json!({ "links": links, "override": true })));
        assert!(lost("HAS", json!({ "links": links, "override": "false" })), "the store reads the text «false» as a yes");
        assert!(!lost("HAS", json!({ "links": links, "override": false })));
        assert!(!lost("EMPTY", json!({ "links": links })) && !lost("NEW", json!({ "links": links })));
    }

    #[test]
    fn a_shape_that_the_store_drops_is_an_error() {
        let ok = |v: Value| characteristic("A", &v).unwrap();
        assert_eq!(ok(json!([{"value":{"ua":"Синій","ru":"Синій"}}])), "Синій");
        assert_eq!(ok(json!(["a", "b"])), json!(["a", "b"]));
        assert_eq!(ok(json!(12)), "12");
        assert_eq!(ok(Value::Null), "");
        assert!(characteristic("A", &json!({"id": 5})).is_err());
        assert!(characteristic("A", &json!({"ua":"Синій","ru":"Синий"})).is_err());
    }

    #[test]
    fn a_payload_is_checked_before_the_network() {
        let bad = |v: Value| load(&args(v)).unwrap_err().message;
        assert!(bad(json!({"products":[{"title":"x"}]})).contains("no article"));
        assert!(bad(json!({"products":[{"article":"1"},{"article":1}]})).contains("two times"));
        assert!(bad(json!({"products":[{"article":"1","icons":[3]}]})).contains("titles"));
        assert!(bad(json!({"productsFile":"list.json"})).contains("absolute"));
        assert!(bad(json!({})).contains("one of them"));
    }

    #[test]
    fn only_real_changes_are_in_the_plan() {
        let now = json!({"article":"A","price":899,"title":{"ua":"Футболка"},"presence":{"id":1,"value":{"ua":"В наявності"}},"parent":{"id":1021,"value":"Одяг"},
            "display_in_showcase":1,"characteristics":{"size":{"ua":"L"}}});
        let want = json!({"article":"A","price":"899.00","title":{"ua":"Футболка нова"},"presence":"В наявності","parent":{"id":1021},"display_in_showcase":true,"characteristics":{"size":"M"}});
        let d = differences(Some(&now), want.as_object().unwrap());
        assert_eq!(d, [json!({"field":"title.ua","from":"Футболка","to":"Футболка нова"}), json!({"field":"characteristics.size","from":"L","to":"M"})]);
        assert_eq!(differences(None, json!({"article":"B","price":1}).as_object().unwrap()), [json!({"field":"price","to":1})]);
        assert!(same_path("Одяг та взуття/Чоловічий одяг", "Одяг та взуття \\ чоловічий одяг") && same_path("A/B", "B"));
        assert!(!same_path("A/B", "A") && !same_path("A/B", ""));
    }

    #[test]
    fn a_big_import_goes_in_parts() {
        let list: Vec<Map<String, Value>> =
            (0..10).map(|i| json!({"article": i.to_string(), "description": "x".repeat(1000)}).as_object().unwrap().clone()).collect();
        let parts = chunks(&list, 3200);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 3, 1]);
        assert_eq!(chunks(&list, 10).len(), 10);
    }
}
