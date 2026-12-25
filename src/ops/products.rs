//! Products as the panel knows them: stock, bulk prices, group actions, merge.
//!
//! The panel addresses a product by its record id, people by its article. Every
//! operation here takes articles and finds the ids itself.

use super::{Ctx, Op};
use crate::admin::Form;
use crate::admin::grid::Row;
use crate::admin::list::Query;
use crate::admin::session::CHECKCODE;
use crate::error::{Result, bad_args, needs_confirm, not_found, rejected, unexpected};
use crate::html;
use crate::op;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use futures_util::future::try_join_all;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const GROUP: &str = "products";
pub const PRODUCTS: u32 = 17;
const ARTICLE_COLUMN: &str = "Артикул";
const LOOKUP: &str = "/adminLegacy/js/lookup.php";

/// Up to this many articles are found by a filter each. More of them: one walk over the list.
const FILTERED_AT_MOST: usize = 4;
/// The public export gives this many products in one answer.
const EXPORT_PAGE: usize = 500;
/// The list form has three fields for a row and PHP cuts a form after 1000 fields.
const ROWS_IN_WRITE: usize = 100;
/// Above this many products the caller says the number.
const MANY_PRODUCTS: usize = 50;
/// Above this change of one price the caller says so.
const BIG_CHANGE_PERCENT: f64 = 50.0;
const DEFAULT_GROUP_LIMIT: usize = 500;
/// Rows of a long result in an answer.
const SHOWN: usize = 100;
/// How long a queued group edit may take before the answer says «not yet».
const QUEUE_WAIT: Duration = Duration::from_secs(40);
const QUEUE_STEP: Duration = Duration::from_secs(2);

const ARTICLES: &str = "Articles, exact";
const IDS: &str = "Record ids, instead of or with articles";

const ITEM: &[crate::schema::Param] = &[req("article", T::Str, ""), opt("price", T::Num, "New price"), opt("priceOld", T::Num, "0 clears it")];

pub const OPS: &[Op] = &[
    op!(Write "horoshop_admin_product_stock_set", "Set warehouse stock",
        "Sets the warehouse stock of one product by a warehouse document. `quantity` is safe to repeat, `delta` moves it again each time. catalog_import cannot set stock.",
        "залишок склад остаток количество кількість наявність приход расход",
        [
            opt("article", T::Str, "Exact article"), opt("productId", T::Id, "Record id, instead of article"),
            opt("quantity", T::Int, "New stock"), opt("delta", T::Int, "Change: +5 or -2"), opt("warehouse", T::Id, "Default: the one the panel selects"), DRY,
        ], stock_set),
    op!(Destructive "horoshop_admin_products_price_set", "Change prices of many products",
        "Prices by article: `items`, or `articles` with mode absolute|percent|amount. Over 50 products needs confirmProductCount, a change over 50 % needs confirmBigChange. Gives `rollback`.",
        "ціна товару цена товара цены подорожчання знижка скидка переоцінка переоценка стара ціна",
        [
            opt("articles", T::List(&T::Str), ARTICLES), opt("items", T::List(&T::Obj(ITEM)), "A price for each article"),
            opt("mode", T::Enum(&["absolute", "percent", "amount"]), "With articles. Default absolute"),
            opt("price", T::Num, "Mode absolute"), opt("percent", T::Num, "Mode percent: -10 is 10 % cheaper"), opt("amount", T::Num, "Mode amount: -50 or 120"),
            opt("priceOld", T::Num, "Old price for all. 0 clears it"), opt("setPriceOldFromCurrent", T::Bool, "Old price := the price of now"),
            opt("roundTo", T::Num, "Step for computed prices. Default 0.01"),
            opt("scaleThreshold", T::Int, "Ask to confirm above fewer products than 50"), opt("changeThresholdPercent", T::Num, "Ask to confirm above less than 50 %"),
            opt("confirmProductCount", T::Int, "The exact number of products"), opt("confirmBigChange", T::Bool, "true: the person agreed to a change over 50 %"),
            opt("allowMissing", T::Bool, "Go on without the articles that do not exist"), DRY,
        ], price_set),
    op!(Write "horoshop_admin_products_group_edit", "Change many products at once",
        "The group actions of the product list: show or hide, presence, sticker, countdown, marketplace, copy. `copy` creates products with the article copy_….",
        "масово массово показати сховати скрыть наявність стікер стикер таймер акція маркетплейс копія скопіювати",
        [
            opt("articles", T::List(&T::Str), ARTICLES), opt("productIds", T::List(&T::Id), IDS),
            req("operation", T::Enum(&["display", "presence", "icons", "countdown", "marketplace", "copy"]), "What to change. The other parameters name their operation"),
            opt("value", T::Bool, "display: show. icons, marketplace: add or remove"),
            opt("presence", T::Id, "Status title or id"), opt("icon", T::Id, "Sticker title or id"), opt("marketplace", T::Id, "Marketplace title or id"),
            opt("endTime", T::Str, "countdown: «YYYY-MM-DD HH:MM» of the store, or ISO with a zone"),
            opt("utcOffsetMinutes", T::Int, "Zone of the store for endTime. Default: Kyiv"),
            opt("message", T::Map, "countdown: text by language, {\"ua\":\"…\"}"), opt("copyImages", T::Bool, "copy: copy the photo files too"),
            opt("maxProducts", T::Int, "Safety limit. Default 500"), DRY,
        ], group_edit),
    op!(Destructive "horoshop_admin_products_merge", "Merge products as variants",
        "The other products become variants of `main`. The panel has no way to split them again.",
        "об'єднати объединить склеїти модифікації модификации варіанти",
        [
            opt("articles", T::List(&T::Str), ARTICLES), opt("productIds", T::List(&T::Id), IDS),
            req("main", T::Id, "Article or id of the product that stays"), DRY,
        ], merge),
    op!(Read "horoshop_admin_export_characteristics", "Excel list of characteristics",
        "Makes an .xlsx with the characteristics of one product template and gives its link. A new file each time.",
        "характеристики шаблон експорт excel xlsx",
        [req("templateId", T::Id, "From horoshop_admin_list entity data_templates")], export_characteristics),
];

// ---- finding products ---------------------------------------------------

/// Rows of the product list for articles and ids, each product one time.
#[derive(Debug, Default)]
pub struct Found {
    pub rows: Vec<Row>,
    pub missing: Vec<String>,
}

pub fn article_of(r: &Row) -> &str {
    r.code.as_deref().unwrap_or("")
}

/// Picks the asked products from rows. Exact match only: «A-1» is not «A-10».
fn pick_rows(rows: &[Row], articles: &[String], ids: &[String]) -> Found {
    let by_article: HashMap<&str, &Row> = rows.iter().rev().map(|r| (article_of(r), r)).collect();
    let by_id: HashMap<&str, &Row> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let (mut found, mut seen) = (Found::default(), HashSet::new());
    let asked = articles.iter().map(|a| (a, by_article.get(a.as_str()))).chain(ids.iter().map(|i| (i, by_id.get(i.as_str()))));
    for (key, row) in asked {
        match row {
            Some(r) if seen.insert(r.id.clone()) => found.rows.push((*r).clone()),
            Some(_) => {}
            None => found.missing.push(key.clone()),
        }
    }
    found
}

pub async fn find_products(c: &Ctx, articles: &[String], ids: &[String]) -> Result<Found> {
    if ids.is_empty() && !articles.is_empty() && articles.len() <= FILTERED_AT_MOST {
        let mut rows = Vec::new();
        for a in articles {
            rows.extend(c.admin().list(&Query::all(PRODUCTS).text(ARTICLE_COLUMN, a).first(160)).await?.rows);
        }
        let found = pick_rows(&rows, articles, ids);
        // A short article matches many others, then only the walk is sure.
        if found.missing.is_empty() || rows.len() < 160 {
            return Ok(found);
        }
    }
    let all = c.admin().list(&Query::all(PRODUCTS)).await?;
    let found = pick_rows(&all.rows, articles, ids);
    if !found.missing.is_empty() && all.missing > 0 {
        return Err(unexpected(format!("The product list came without {} rows, so «not found» is not sure", all.missing)).hint("Repeat the call"));
    }
    Ok(found)
}

/// The same products through the public API, by article. An independent view of a write.
pub async fn export(c: &Ctx, articles: &[String], fields: &[&str]) -> Result<HashMap<String, Value>> {
    let ask =
        articles.chunks(EXPORT_PAGE).map(|part| c.api("catalog/export", json!({ "expr": { "article": part }, "limit": part.len(), "includedParams": fields })));
    let mut out = HashMap::new();
    for page in try_join_all(ask).await? {
        for p in page["products"].as_array().into_iter().flatten() {
            out.insert(text_of(&p["article"]), p.clone());
        }
    }
    Ok(out)
}

/// The products of a call: `articles` and `productIds`.
async fn asked(c: &Ctx, a: &Args) -> Result<Found> {
    let (articles, ids) = (a.strs("articles"), a.strs("productIds"));
    if articles.is_empty() && ids.is_empty() {
        return Err(bad_args("Pass articles or productIds"));
    }
    find_products(c, &articles, &ids).await
}

fn shown(list: &[Value]) -> Value {
    json!(list.iter().take(SHOWN).collect::<Vec<_>>())
}

// ---- stock --------------------------------------------------------------

#[derive(Debug, PartialEq)]
struct Ledger {
    article: String,
    stock: i64,
    warehouse: String,
}

/// Reads the form «income» of one product: its stock and the selected warehouse.
fn ledger_of(src: &str, id: &str) -> Option<Ledger> {
    let input = format!("transfer[{id}]");
    let row = src.split("<tr").find(|r| r.contains(&input))?;
    let cells: Vec<String> = html::tags(row).filter(|t| t.opens("td")).map(|t| html::text(html::inner(row, &t))).collect();
    let form = Form::fragment(src);
    let warehouse = form.get("transfer_warehouse").unwrap_or("1").to_string();
    Some(Ledger { article: cells.first()?.clone(), stock: cells.get(2)?.replace([' ', '\u{a0}'], "").parse::<f64>().ok()? as i64, warehouse })
}

async fn ledger(c: &Ctx, id: &str, warehouse: Option<&str>) -> Result<Ledger> {
    let fields = [("load", "transfer_income"), ("ids[]", id), ("ware_id", warehouse.unwrap_or("1")), ("checkcode", CHECKCODE)];
    let r = c.admin().post_form(LOOKUP, &fields).await?.done("The stock form did not open")?;
    ledger_of(r.response["html"].as_str().unwrap_or(""), id).ok_or_else(|| unexpected(format!("The stock form has no product {id}")).hint("Check the id"))
}

/// The stock after the call, from `quantity` or `delta`.
fn stock_target(now: i64, quantity: Option<i64>, delta: Option<i64>) -> Result<i64> {
    let target = match (quantity, delta) {
        (Some(q), None) => q,
        (None, Some(d)) => now + d,
        _ => return Err(bad_args("Pass quantity or delta, one of them")),
    };
    if target < 0 {
        return Err(bad_args(format!("The stock would be {target}")).hint("Stock cannot be less than 0"));
    }
    Ok(target)
}

async fn stock_set(c: &Ctx, a: &Args) -> Result<Value> {
    let (quantity, delta) = (a.int("quantity"), a.int("delta"));
    stock_target(i64::MAX / 2, quantity, delta.map(|_| 0))?;
    let id = match (a.str("article"), a.str("productId")) {
        (Some(article), None) => {
            let found = find_products(c, &[article.to_string()], &[]).await?;
            found.rows.first().map(|r| r.id.clone()).ok_or_else(|| not_found(format!("There is no product with the article «{article}»")))?
        }
        (None, Some(id)) => id.to_string(),
        _ => return Err(bad_args("Pass article or productId, one of them")),
    };
    let now = ledger(c, &id, a.str("warehouse")).await?;
    let warehouse = a.str("warehouse").map_or(now.warehouse.clone(), String::from);
    let target = stock_target(now.stock, quantity, delta)?;
    let mut out = json!({ "article": now.article, "productId": id, "warehouse": warehouse, "from": now.stock, "to": target });
    if a.dry() || target == now.stock {
        out["dryRun"] = json!(a.dry());
        if target == now.stock {
            out["note"] = json!("The stock is this already");
        }
        return Ok(out);
    }
    let amount = (target - now.stock).abs().to_string();
    let field = format!("transfer[{id}]");
    let kind = if target > now.stock { "1" } else { "2" };
    let fields = [("load", "transfer_inout_save"), ("type", kind), ("transfer_warehouse", &warehouse), (&field, &amount), ("checkcode", CHECKCODE)];
    c.admin().post_form(LOOKUP, &fields).await?.done("The stock document was not saved")?;
    let after = ledger(c, &id, Some(&warehouse)).await?;
    if after.stock != target {
        return Err(rejected(format!("The document went, but the stock is {} and not {target}", after.stock)).hint("Read the stock again before you repeat"));
    }
    out["saved"] = json!(true);
    Ok(out)
}

// ---- prices -------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Absolute,
    Percent(f64),
    Amount(f64),
}

/// What the caller wants for one article.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Want {
    price: Option<f64>,
    price_old: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
struct Line {
    article: String,
    id: String,
    was: f64,
    was_old: f64,
    /// None: this price is not written.
    price: Option<f64>,
    price_old: Option<f64>,
    discount: f64,
}

#[derive(Debug, Clone, Copy)]
struct Rules {
    mode: Mode,
    all: Want,
    old_from_current: bool,
    round_to: f64,
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn step(v: f64, to: f64) -> f64 {
    cents((v / to).round() * to)
}

/// A price as the form takes it: no exponent, no trailing zeros.
fn price_text(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn money(name: &str, v: f64) -> Result<f64> {
    if (cents(v) - v).abs() > 1e-9 {
        return Err(bad_args(format!("{name} = {v} has more than 2 decimals")));
    }
    Ok(cents(v))
}

fn line(article: &str, id: &str, was: (f64, f64, f64), want: Want, r: &Rules) -> Line {
    let (price, old, discount) = was;
    let new = match r.mode {
        Mode::Absolute => want.price.or(r.all.price),
        Mode::Percent(p) => Some(step(price * (1.0 + p / 100.0), r.round_to)),
        Mode::Amount(x) => Some(step(price + x, r.round_to)),
    };
    let price_old = if r.old_from_current { Some(price) } else { want.price_old.or(r.all.price_old) };
    Line { article: article.into(), id: id.into(), was: price, was_old: old, price: new, price_old, discount }
}

impl Line {
    /// The change of the price in percent. None: from zero, or the price stays.
    fn percent(&self) -> Option<f64> {
        self.price.filter(|_| self.was > 0.0).map(|p| cents((p - self.was) / self.was * 100.0))
    }

    fn big(&self, limit: f64) -> bool {
        self.price.is_some_and(|p| if self.was > 0.0 { ((p - self.was) / self.was * 100.0).abs() > limit } else { p != 0.0 })
    }

    fn changes(&self) -> bool {
        self.price.is_some_and(|p| (p - self.was).abs() >= 0.005) || self.price_old.is_some_and(|p| (p - self.was_old).abs() >= 0.005)
    }

    fn cells(&self) -> Vec<(String, String)> {
        let cell = |n: &str, v: Option<f64>| v.map(|v| (n.to_string(), price_text(v)));
        [cell("price", self.price), cell("price_old", self.price_old)].into_iter().flatten().collect()
    }

    fn to_json(&self) -> Value {
        let mut v = json!({ "article": self.article, "from": self.was, "to": self.price.unwrap_or(self.was) });
        if let Some(p) = self.percent() {
            v["percent"] = json!(p);
        }
        if let Some(old) = self.price_old {
            v["priceOld"] = json!({ "from": self.was_old, "to": old });
        }
        v
    }
}

/// Why a write does not go yet. A dry run shows the same.
fn blockers(lines: &[Line], missing: &[String], a: &Args) -> Vec<String> {
    let mut out = Vec::new();
    if !missing.is_empty() && !a.flag("allowMissing") {
        let few: Vec<&String> = missing.iter().take(20).collect();
        out.push(format!("{} articles do not exist: {few:?}. Fix them or pass allowMissing:true", missing.len()));
    }
    let many = a.int("scaleThreshold").map_or(MANY_PRODUCTS, |n| (n.max(0) as usize).min(MANY_PRODUCTS));
    match a.int("confirmProductCount") {
        Some(n) if n != lines.len() as i64 => out.push(format!("confirmProductCount is {n}, but {} products were found", lines.len())),
        None if lines.len() > many => out.push(format!("This changes {} products: pass confirmProductCount:{}", lines.len(), lines.len())),
        _ => {}
    }
    let limit = a.num("changeThresholdPercent").map_or(BIG_CHANGE_PERCENT, |p| p.min(BIG_CHANGE_PERCENT));
    let big: Vec<String> = lines.iter().filter(|l| l.big(limit)).map(|l| format!("{} {} → {}", l.article, l.was, l.price.unwrap_or(l.was))).collect();
    if !big.is_empty() && !a.flag("confirmBigChange") {
        let few: Vec<&String> = big.iter().take(15).collect();
        out.push(format!("{} prices move more than {limit} %: {few:?}. Pass confirmBigChange:true", big.len()));
    }
    out
}

/// The same operation with the old prices. A price of 0 cannot be written back.
fn rollback(lines: &[Line]) -> Value {
    let items: Vec<Value> = lines
        .iter()
        .filter(|l| l.changes())
        .map(|l| {
            let mut v = json!({ "article": l.article });
            if l.price.is_some() && l.was > 0.0 {
                v["price"] = json!(l.was);
            }
            if l.price_old.is_some() {
                v["priceOld"] = json!(l.was_old);
            }
            v
        })
        .collect();
    let back: Vec<Line> =
        lines.iter().filter(|l| l.changes()).map(|l| Line { was: l.price.unwrap_or(l.was), price: l.price.map(|_| l.was), ..l.clone() }).collect();
    let mut out = json!({ "items": items, "dryRun": false });
    if back.len() > MANY_PRODUCTS {
        out["confirmProductCount"] = json!(back.len());
    }
    if back.iter().any(|l| l.big(BIG_CHANGE_PERCENT)) {
        out["confirmBigChange"] = json!(true);
    }
    out
}

/// The arguments of a price call as wishes per article, and the shared rules.
fn price_wishes(a: &Args) -> Result<(Vec<(String, Want)>, Rules)> {
    let (items, articles) = (a.list("items"), a.strs("articles"));
    if items.is_empty() == articles.is_empty() {
        return Err(bad_args("Pass items, or articles with a mode. One of them"));
    }
    let given = |k: &str| a.num(k).map(|v| money(k, v)).transpose();
    let all = Want { price: given("price")?, price_old: given("priceOld")? };
    let old_from_current = a.flag("setPriceOldFromCurrent");
    if old_from_current && all.price_old.is_some() {
        return Err(bad_args("priceOld and setPriceOldFromCurrent both set the old price"));
    }
    let round_to = a.num("roundTo").unwrap_or(0.01);
    if !round_to.is_finite() || round_to <= 0.0 {
        return Err(bad_args("roundTo is a step over 0, e.g. 1 or 10"));
    }
    let (percent, amount) = (a.num("percent"), given("amount")?);
    let mode = match (a.str("mode").unwrap_or("absolute"), percent, amount) {
        ("absolute", None, None) => Mode::Absolute,
        ("percent", Some(p), None) => Mode::Percent(p),
        ("amount", None, Some(x)) => Mode::Amount(x),
        _ => return Err(bad_args("The mode and the number do not fit: percent with `percent`, amount with `amount`, absolute with `price`")),
    };
    if mode != Mode::Absolute && (all.price.is_some() || !items.is_empty()) {
        return Err(bad_args("A computed mode takes articles and no `price`"));
    }
    let rules = Rules { mode, all, old_from_current, round_to };
    if items.is_empty() {
        if mode == Mode::Absolute && all == Want::default() && !old_from_current {
            return Err(bad_args("Nothing to change: pass price, priceOld or setPriceOldFromCurrent"));
        }
        return Ok((articles.into_iter().map(|a| (a, Want::default())).collect(), rules));
    }
    if all.price.is_some() {
        return Err(bad_args("items have their own prices"));
    }
    let mut out: Vec<(String, Want)> = Vec::new();
    for it in items {
        let article = text_of(&it["article"]);
        let part = |k: &str| it[k].as_f64().map(|v| money(k, v)).transpose();
        let want = Want { price: part("price")?, price_old: part("priceOld")? };
        if out.iter().any(|(x, _)| *x == article) {
            return Err(bad_args(format!("«{article}» is in items two times")));
        }
        if want == Want::default() && all.price_old.is_none() && !old_from_current {
            return Err(bad_args(format!("«{article}» has no price and no priceOld")));
        }
        out.push((article, want));
    }
    Ok((out, rules))
}

/// A price of 0 or less is never right, with no way to confirm it.
fn refuse_impossible(lines: &[Line]) -> Result<()> {
    let bad: Vec<String> =
        lines.iter().filter(|l| l.price.is_some_and(|p| p <= 0.0)).take(15).map(|l| format!("{} {} → {}", l.article, l.was, l.price.unwrap_or(0.0))).collect();
    if !bad.is_empty() {
        return Err(bad_args(format!("A price of 0 or less is refused: {}", bad.join(", "))));
    }
    if lines.iter().any(|l| l.price_old.is_some_and(|p| p < 0.0)) {
        return Err(bad_args("priceOld cannot be negative. 0 clears it"));
    }
    Ok(())
}

async fn price_set(c: &Ctx, a: &Args) -> Result<Value> {
    let (wishes, rules) = price_wishes(a)?;
    let articles: Vec<String> = wishes.iter().map(|(a, _)| a.clone()).collect();
    let found = find_products(c, &articles, &[]).await?;
    if found.rows.is_empty() {
        return Err(not_found(format!("None of the {} articles exists", articles.len())));
    }
    let known: Vec<String> = found.rows.iter().map(|r| article_of(r).to_string()).collect();
    let before = export(c, &known, &["article", "price", "price_old", "discount"]).await?;
    let mut lines = Vec::new();
    for row in &found.rows {
        let article = article_of(row);
        let p = before.get(article).ok_or_else(|| unexpected(format!("The public API does not give «{article}», so its old price is not known")))?;
        let num = |k: &str| p[k].as_f64().unwrap_or_else(|| text_of(&p[k]).parse().unwrap_or(0.0));
        let want = wishes.iter().find(|(a, _)| a == article).map(|(_, w)| *w).unwrap_or_default();
        lines.push(line(article, &row.id, (num("price"), num("price_old"), num("discount")), want, &rules));
    }
    refuse_impossible(&lines)?;
    let blocked = blockers(&lines, &found.missing, a);
    let mut warnings = Vec::new();
    let low: Vec<&str> = lines
        .iter()
        .filter(|l| l.changes())
        .filter(|l| {
            let (old, price) = (l.price_old.unwrap_or(l.was_old), l.price.unwrap_or(l.was));
            old > 0.0 && old <= price
        })
        .map(|l| l.article.as_str())
        .take(20)
        .collect();
    if !low.is_empty() {
        warnings.push(format!("The old price is not higher than the price: {}", low.join(", ")));
    }
    let discounted: Vec<&str> = lines.iter().filter(|l| l.discount != 0.0).map(|l| l.article.as_str()).take(20).collect();
    if !discounted.is_empty() {
        warnings.push(format!("These have a discount, so buyers see a lower price than this one: {}", discounted.join(", ")));
    }
    let table: Vec<Value> = lines.iter().map(Line::to_json).collect();
    let mut out = json!({ "total": lines.len(), "products": shown(&table) });
    if !found.missing.is_empty() {
        out["notFound"] = json!(found.missing);
    }
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        if !blocked.is_empty() {
            out["blocked"] = json!(blocked);
        }
        return Ok(out);
    }
    if !blocked.is_empty() {
        return Err(needs_confirm(blocked.join(". ")));
    }
    let writes: Vec<(String, Vec<(String, String)>)> = lines.iter().filter(|l| l.changes()).map(|l| (l.id.clone(), l.cells())).collect();
    for (n, part) in writes.chunks(ROWS_IN_WRITE).enumerate() {
        if let Err(e) = c.admin().grid_update(PRODUCTS, part).await {
            return Err(e.hint(format!("{} products before this portion are written. Undo: {}", n * ROWS_IN_WRITE, rollback(&lines))));
        }
    }
    let after = export(c, &known, &["article", "price", "price_old"]).await?;
    let wrong: Vec<Value> = lines
        .iter()
        .filter(|l| l.changes())
        .filter_map(|l| {
            let p = after.get(&l.article)?;
            let differs = |k: &str, want: Option<f64>| want.is_some_and(|w| (p[k].as_f64().unwrap_or(-1.0) - w).abs() >= 0.005);
            (differs("price", l.price) || differs("price_old", l.price_old))
                .then(|| json!({ "article": l.article, "price": p["price"], "priceOld": p["price_old"] }))
        })
        .collect();
    out["saved"] = json!(wrong.is_empty());
    out["changed"] = json!(writes.len() - wrong.len().min(writes.len()));
    if !wrong.is_empty() {
        out["notSaved"] = shown(&wrong);
    }
    out["rollback"] = rollback(&lines);
    Ok(out)
}

// ---- group actions ------------------------------------------------------

/// Days since 1970-01-01 of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// Summer time in Kyiv: from the last Sunday of March to the last Sunday of October.
fn kyiv_offset(y: i64, m: i64, d: i64) -> i64 {
    // 1970-01-01 was a Thursday, so (days + 4) % 7 is the day of the week from Sunday.
    let last_sunday = |month: i64| days(y, month, 31) - (days(y, month, 31) + 4).rem_euclid(7);
    let day = days(y, m, d);
    if day >= last_sunday(3) && day < last_sunday(10) { 180 } else { 120 }
}

/// `YYYY-MM-DD HH:MM[:SS]` of the store or ISO with `Z` / `+03:00` → epoch and the store's wall clock.
fn end_time(text: &str, offset: Option<i64>) -> Result<(i64, String)> {
    let wrong = || bad_args(format!("endTime «{text}» is not «YYYY-MM-DD HH:MM» and not ISO with a zone"));
    let s = text.trim();
    let (body, zone) = match s.find(['Z', '+']).or_else(|| s.get(10..).and_then(|t| t.find('-')).map(|i| i + 10)) {
        Some(i) => (&s[..i], Some(&s[i..])),
        None => (s, None),
    };
    let parts: Vec<i64> = body.split(['-', 'T', ' ', ':']).map(|p| p.split('.').next().unwrap_or("").parse().map_err(|_| wrong())).collect::<Result<_>>()?;
    let &[y, m, d, h, mi, ref rest @ ..] = parts.as_slice() else { return Err(wrong()) };
    let sec = rest.first().copied().unwrap_or(0);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..60).contains(&sec) || rest.len() > 1 {
        return Err(wrong());
    }
    let wall = days(y, m, d) * 86_400 + h * 3600 + mi * 60 + sec;
    let store_offset = offset.unwrap_or_else(|| kyiv_offset(y, m, d));
    let zone_offset = match zone {
        None => store_offset,
        Some("Z") => 0,
        Some(z) => {
            let digits: String = z[1..].chars().filter(char::is_ascii_digit).collect();
            let n: i64 = digits.parse().map_err(|_| wrong())?;
            let minutes = if digits.len() > 2 { n / 100 * 60 + n % 100 } else { n * 60 };
            if z.starts_with('-') { -minutes } else { minutes }
        }
    };
    let epoch = wall - zone_offset * 60;
    let local = epoch + store_offset * 60;
    let (y, m, d) = civil(local.div_euclid(86_400));
    let t = local.rem_euclid(86_400);
    Ok((epoch, format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)))
}

/// Picks one option of the store by id or by title. The panel says «OK» to an unknown id.
fn pick_option(options: &[(String, String)], wanted: &str, what: &str) -> Result<(String, String)> {
    let w = wanted.trim().to_lowercase();
    options.iter().find(|(id, _)| *id == w).or_else(|| options.iter().find(|(_, t)| t.to_lowercase() == w)).cloned().ok_or_else(|| {
        let list: Vec<String> = options.iter().map(|(i, t)| format!("{i}={t}")).collect();
        not_found(format!("There is no {what} «{wanted}»")).hint(format!("This store has: {}", list.join(", ")))
    })
}

/// The choices of the dialog of one group action.
async fn dialog_options(c: &Ctx, dialog: &str, id: &str) -> Result<Vec<(String, String)>> {
    let r = c.admin().post_form("/group_products_edit/renderModal/", &[("type", dialog), ("productIds[]", id)]).await?.done("The dialog did not open")?;
    let form = Form::fragment(r.response["html"].as_str().unwrap_or(""));
    let select = form.select_of("id").ok_or_else(|| unexpected(format!("The dialog «{dialog}» has no list to choose from")))?;
    Ok(select.options.iter().map(|o| (o.value.clone(), o.label.clone())).collect())
}

/// What one group action does: the cell or the request, and how to see it in the export.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Display(bool),
    Presence { id: String, title: String },
    Icon { id: String, title: String, on: bool },
    Marketplace { id: String, title: String, on: bool },
    Countdown { epoch: i64, local: String, message: Vec<(String, String)> },
}

impl Action {
    fn field(&self) -> &'static str {
        match self {
            Action::Display(_) => "display_in_showcase",
            Action::Presence { .. } => "presence",
            Action::Icon { .. } => "icons",
            Action::Marketplace { .. } => "export_to_marketplace",
            Action::Countdown { .. } => "countdown_end_time",
        }
    }

    fn label(&self) -> String {
        match self {
            Action::Display(on) => if *on { "show on the site" } else { "hide from the site" }.into(),
            Action::Presence { id, title } => format!("presence → {title} (id {id})"),
            Action::Icon { id, title, on } => format!("{} the sticker {title} (id {id})", if *on { "add" } else { "remove" }),
            Action::Marketplace { id, title, on } => format!("{} {title} (id {id})", if *on { "send to" } else { "take out of" }),
            Action::Countdown { epoch, local, .. } => format!("countdown ends {local} of the store (epoch {epoch})"),
        }
    }

    /// The fields of the request `doEdit`. Empty for `display`, that is a cell of the list.
    fn request(&self) -> Vec<(String, String)> {
        let one = |k: String, v: &str| vec![(k, v.to_string())];
        let flag = |on: &bool| if *on { "1" } else { "0" };
        match self {
            Action::Display(_) => Vec::new(),
            Action::Presence { id, .. } => one("actions[presence]".into(), id),
            Action::Icon { id, on, .. } => one(format!("actions[icons][{id}]"), flag(on)),
            Action::Marketplace { id, on, .. } => one(format!("actions[export_to_marketplace][{id}]"), flag(on)),
            Action::Countdown { epoch, message, .. } => {
                let mut f = one("actions[countdown_end_time]".into(), &epoch.to_string());
                f.extend(message.iter().map(|(l, t)| (format!("actions[countdown_offer_message][{l}]"), t.clone())));
                f
            }
        }
    }

    /// The value of a product in the export, short.
    fn seen(&self, p: &Value) -> Value {
        let ids = |v: &Value| json!(v.as_array().into_iter().flatten().map(|i| if i.is_object() { text_of(&i["id"]) } else { text_of(i) }).collect::<Vec<_>>());
        let v = &p[self.field()];
        match self {
            Action::Display(_) | Action::Countdown { .. } => v.clone(),
            Action::Presence { .. } => v["id"].clone(),
            Action::Icon { .. } | Action::Marketplace { .. } => ids(v),
        }
    }

    /// True when the product has the wanted value.
    fn holds(&self, p: &Value) -> bool {
        let seen = self.seen(p);
        // The export gives stickers as titles or as objects with an id, so both count.
        let has = |id: &str, title: &str| seen.as_array().is_some_and(|l| l.iter().any(|x| x == id || text_of(x).eq_ignore_ascii_case(title)));
        match self {
            Action::Display(on) => text_of(&seen) == if *on { "1" } else { "0" },
            Action::Presence { id, .. } => text_of(&seen) == *id,
            Action::Icon { id, title, on } | Action::Marketplace { id, title, on } => has(id, title) == *on,
            Action::Countdown { local, .. } => seen.as_str() == Some(local),
        }
    }
}

async fn action_of(c: &Ctx, a: &Args, operation: &str, sample: &str) -> Result<Action> {
    let need = |k: &str| a.str(k).ok_or_else(|| bad_args(format!("operation {operation} needs `{k}`")));
    let on = || a.bool("value").ok_or_else(|| bad_args(format!("operation {operation} needs `value` true or false")));
    Ok(match operation {
        "display" => Action::Display(on()?),
        "presence" => {
            let wanted = need("presence")?;
            let (id, title) = pick_option(&dialog_options(c, "changePresence", sample).await?, wanted, "presence")?;
            Action::Presence { id, title }
        }
        "icons" => {
            let (wanted, on) = (need("icon")?, on()?);
            let (id, title) = pick_option(&dialog_options(c, "changeIcons", sample).await?, wanted, "sticker")?;
            Action::Icon { id, title, on }
        }
        "marketplace" => {
            let (wanted, on) = (need("marketplace")?, on()?);
            let (id, title) = pick_option(&dialog_options(c, "exportToMarketplace", sample).await?, wanted, "marketplace")?;
            Action::Marketplace { id, title, on }
        }
        _ => {
            let (epoch, local) = end_time(need("endTime")?, a.int("utcOffsetMinutes"))?;
            let message = a.map("message").into_iter().flatten().map(|(l, t)| (if l == "uk" { "ua".into() } else { l.clone() }, text_of(t))).collect();
            Action::Countdown { epoch, local, message }
        }
    })
}

/// Sends the action. True: the store put it into a queue.
async fn apply(c: &Ctx, action: &Action, ids: &[String]) -> Result<bool> {
    if let Action::Display(on) = action {
        let cell = vec![("display_in_showcase".to_string(), if *on { "1" } else { "0" }.to_string())];
        let rows: Vec<(String, Vec<(String, String)>)> = ids.iter().map(|id| (id.clone(), cell.clone())).collect();
        for part in rows.chunks(ROWS_IN_WRITE) {
            c.admin().grid_update(PRODUCTS, part).await?;
        }
        return Ok(false);
    }
    let mut f: Vec<(String, String)> = ids.iter().map(|id| ("products[]".to_string(), id.clone())).collect();
    f.extend(action.request());
    let r = c.admin().post_form("/group_products_edit/doEdit/", &f).await?.done("The group action was not accepted")?;
    Ok(r.response["isQueue"] == json!(true) || r.response["isFinished"] == json!(false))
}

async fn group_edit(c: &Ctx, a: &Args) -> Result<Value> {
    let operation = a.need("operation")?;
    let found = asked(c, a).await?;
    if found.rows.is_empty() {
        return Err(not_found(format!("No such products: {}", found.missing.join(", "))));
    }
    let max = a.int("maxProducts").map_or(DEFAULT_GROUP_LIMIT, |n| n.max(0) as usize);
    if found.rows.len() > max {
        return Err(bad_args(format!("This touches {} products, the limit is {max}", found.rows.len())).hint("Raise maxProducts"));
    }
    if operation == "copy" {
        return copy(c, a, found).await;
    }
    let ids: Vec<String> = found.rows.iter().map(|r| r.id.clone()).collect();
    let articles: Vec<String> = found.rows.iter().map(|r| article_of(r).to_string()).collect();
    let action = action_of(c, a, operation, &ids[0]).await?;
    let fields = ["article", action.field()];
    let before = export(c, &articles, &fields).await?;
    let was = |article: &str| before.get(article).map_or(Value::Null, |p| action.seen(p));
    let mut out = json!({ "operation": operation, "change": action.label(), "total": ids.len() });
    if !found.missing.is_empty() {
        out["notFound"] = json!(found.missing);
    }
    if a.dry() {
        let plan: Vec<Value> =
            articles.iter().map(|x| json!({ "article": x, "now": was(x), "alreadySet": before.get(x).is_some_and(|p| action.holds(p)) })).collect();
        out["dryRun"] = json!(true);
        out["products"] = shown(&plan);
        return Ok(out);
    }
    let queued = apply(c, &action, &ids).await?;
    let started = std::time::Instant::now();
    let (after, left) = loop {
        let after = export(c, &articles, &fields).await?;
        let left: Vec<String> = articles.iter().filter(|x| !after.get(*x).is_some_and(|p| action.holds(p))).cloned().collect();
        if left.is_empty() || !queued || started.elapsed() >= QUEUE_WAIT {
            break (after, left);
        }
        tokio::time::sleep(QUEUE_STEP).await;
    };
    let rows: Vec<Value> =
        articles.iter().map(|x| json!({ "article": x, "from": was(x), "to": after.get(x).map_or(Value::Null, |p| action.seen(p)) })).collect();
    out["saved"] = json!(left.is_empty());
    out["products"] = shown(&rows);
    if !left.is_empty() {
        out["notSaved"] = json!(left.iter().take(SHOWN).collect::<Vec<_>>());
        if queued {
            out["note"] = json!("The store still has these in its queue: read them again later");
        }
    }
    Ok(out)
}

async fn copy(c: &Ctx, a: &Args, found: Found) -> Result<Value> {
    let ids: Vec<String> = found.rows.iter().map(|r| r.id.clone()).collect();
    let copies: Vec<String> = found.rows.iter().map(|r| format!("copy_{}", article_of(r))).collect();
    let there = find_products(c, &copies, &[]).await?;
    let taken: Vec<&str> = there.rows.iter().map(article_of).collect();
    let mut out = json!({ "operation": "copy", "total": ids.len(), "newArticles": copies.iter().take(SHOWN).collect::<Vec<_>>() });
    if !taken.is_empty() {
        out["alreadyExist"] = json!(taken);
    }
    if !found.missing.is_empty() {
        out["notFound"] = json!(found.missing);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    if !taken.is_empty() {
        return Err(bad_args(format!("These copies exist already: {}", taken.join(", "))).hint("Delete them or give them other articles first"));
    }
    let mut f: Vec<(&str, &str)> = vec![("load", "copy_products"), ("copy_files", if a.flag("copyImages") { "1" } else { "0" })];
    f.extend(ids.iter().map(|id| ("ids[]", id.as_str())));
    c.admin().post_form("/adminLegacy/js/projectAjax.php", &f).await?.done("The products were not copied")?;
    let made = find_products(c, &copies, &[]).await?;
    out["saved"] = json!(made.missing.is_empty());
    out["created"] = shown(&made.rows.iter().map(|r| json!({ "article": article_of(r), "id": r.id })).collect::<Vec<_>>());
    if !made.missing.is_empty() {
        out["notCreated"] = json!(made.missing);
    }
    Ok(out)
}

// ---- merge --------------------------------------------------------------

async fn merge(c: &Ctx, a: &Args) -> Result<Value> {
    let found = asked(c, a).await?;
    if found.rows.len() < 2 {
        return Err(bad_args(format!("A merge needs 2 products or more, found {}", found.rows.len())).hint(format!("Not found: {}", found.missing.join(", "))));
    }
    if !found.missing.is_empty() {
        return Err(not_found(format!("No such products: {}", found.missing.join(", "))));
    }
    let want = a.need("main")?;
    let main = found.rows.iter().find(|r| article_of(r) == want).or_else(|| found.rows.iter().find(|r| r.id == want));
    let main = main.ok_or_else(|| bad_args(format!("main «{want}» is not one of the merged products")))?;
    let (main_id, main_article) = (main.id.clone(), article_of(main).to_string());
    let articles: Vec<String> = found.rows.iter().map(|r| article_of(r).to_string()).collect();
    let others: Vec<&String> = articles.iter().filter(|x| **x != main_article).collect();
    let mut out = json!({ "main": main_article, "become variants": others });
    if a.dry() {
        out["dryRun"] = json!(true);
        out["warning"] = json!("No way back");
        return Ok(out);
    }
    let mut f: Vec<(String, String)> = vec![("action".into(), "go-merge".into()), ("main-node".into(), main_id)];
    f.extend(found.rows.iter().map(|r| (format!("participate[{}]", r.id), r.id.clone())));
    let r = c.admin().send(crate::net::Req::post_form(format!("/adminLegacy/data.php?handler={PRODUCTS}"), &f)).await?;
    if r.status >= 400 {
        return Err(rejected(format!("The merge was not accepted: HTTP {}", r.status)));
    }
    // The answer is the whole list page, so the public API is the proof.
    let after = export(c, &articles, &["article", "parent_article"]).await?;
    let left: Vec<&String> = articles.iter().filter(|x| after.get(*x).is_none_or(|p| text_of(&p["parent_article"]) != main_article)).collect();
    out["saved"] = json!(left.is_empty());
    if !left.is_empty() {
        out["notMerged"] = json!(left);
    }
    Ok(out)
}

// ---- characteristics ----------------------------------------------------

async fn export_characteristics(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("templateId")?;
    // The endpoint makes a file also for a template that does not exist.
    let templates = c.admin().templates().await?;
    let Some(template) = templates.iter().find(|t| t.id == id) else {
        let list: Map<String, Value> = templates.iter().map(|t| (t.id.clone(), json!(t.name))).collect();
        return Err(not_found(format!("There is no product template {id}")).hint(format!("Templates: {}", Value::Object(list))));
    };
    let r = c.admin().post_form("/adminLegacy/export/excel-spec.php", &[("hid", id), ("action", "step-2")]).await?.done("No export file")?;
    let link = r.response["link"].as_str().or_else(|| r.body["link"].as_str()).ok_or_else(|| unexpected("The store gave no link"))?;
    Ok(json!({ "templateId": id, "template": template.name, "link": link }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, article: &str) -> Row {
        Row { id: id.into(), code: Some(article.into()), ..Row::default() }
    }

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn an_article_matches_only_itself() {
        let rows = [row("1", "A-10"), row("2", "A-1")];
        let f = pick_rows(&rows, &["A-1".into(), "A".into()], &["2".into(), "1".into()]);
        assert_eq!(f.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert_eq!(f.missing, ["A"]);
    }

    #[test]
    fn the_stock_form_gives_stock_and_warehouse() {
        let html = r#"<form><select name="transfer_warehouse"><option value="1" selected>Склад</option></select><table><thead><tr><th>Код</th></tr></thead>
            <tbody><tr><td>ART-1</td><td>Name</td><td>7</td><td><input name="transfer[440]" value="0"></td></tr></tbody></table></form>"#;
        assert_eq!(ledger_of(html, "440"), Some(Ledger { article: "ART-1".into(), stock: 7, warehouse: "1".into() }));
        assert_eq!(ledger_of(html, "441"), None);
        assert_eq!(stock_target(7, None, Some(-2)).unwrap(), 5);
        assert!(stock_target(1, None, Some(-2)).is_err() && stock_target(1, Some(1), Some(1)).is_err());
    }

    fn lines(a: &Args, now: (f64, f64)) -> Vec<Line> {
        let (wishes, rules) = price_wishes(a).unwrap();
        wishes.iter().map(|(x, w)| line(x, "1", (now.0, now.1, 0.0), *w, &rules)).collect()
    }

    #[test]
    fn a_price_plan_counts_and_asks() {
        let a = args(json!({"articles":["A"],"mode":"percent","percent":-60,"setPriceOldFromCurrent":true,"roundTo":1}));
        let l = lines(&a, (99.0, 0.0));
        assert_eq!((l[0].price, l[0].price_old), (Some(40.0), Some(99.0)));
        assert_eq!(l[0].cells(), [("price".into(), "40".into()), ("price_old".into(), "99".into())]);
        assert!(blockers(&l, &[], &a)[0].contains("confirmBigChange"));
        let back = rollback(&l);
        assert_eq!(back["items"], json!([{"article":"A","price":99.0,"priceOld":0.0}]));
        assert_eq!(back["confirmBigChange"], true);
        let a = args(json!({"items":[{"article":"A","price":110}],"confirmProductCount":2}));
        assert!(blockers(&lines(&a, (100.0, 0.0)), &["B".into()], &a).iter().any(|b| b.contains("confirmProductCount")));
    }

    #[test]
    fn many_products_need_the_exact_number() {
        let names: Vec<String> = (0..51).map(|i| i.to_string()).collect();
        let a = args(json!({ "articles": names, "price": 101, "scaleThreshold": 900 }));
        assert!(blockers(&lines(&a, (100.0, 0.0)), &[], &a)[0].contains("confirmProductCount:51"));
        let a = args(json!({ "articles": names, "price": 101, "confirmProductCount": 51 }));
        assert!(blockers(&lines(&a, (100.0, 0.0)), &[], &a).is_empty());
    }

    #[test]
    fn impossible_prices_and_mixed_orders_are_errors() {
        let a = args(json!({"articles":["A"],"mode":"amount","amount":-100}));
        assert!(refuse_impossible(&lines(&a, (100.0, 0.0))).is_err());
        for bad in [json!({"articles":["A"]}), json!({"articles":["A"],"percent":5}), json!({"articles":["A"],"price":1.234}), json!({"price":1})] {
            assert!(price_wishes(&args(bad.clone())).is_err(), "{bad}");
        }
        assert_eq!(price_text(719.1), "719.1");
        assert_eq!(price_text(100.0), "100");
    }

    #[test]
    fn the_end_time_is_the_wall_clock_of_the_store() {
        assert_eq!(end_time("2026-12-31 23:59", None).unwrap(), (1_798_754_340, "2026-12-31 23:59:00".into()));
        assert_eq!(end_time("2026-08-15T12:00:00Z", None).unwrap(), (1_786_795_200, "2026-08-15 15:00:00".into()));
        assert_eq!(end_time("2026-08-15T12:00:00+03:00", Some(0)).unwrap().1, "2026-08-15 09:00:00");
        assert_eq!((kyiv_offset(2026, 3, 28), kyiv_offset(2026, 3, 29), kyiv_offset(2026, 10, 25)), (120, 180, 120));
        assert!(end_time("tomorrow", None).is_err());
    }

    #[test]
    fn a_group_action_knows_when_it_is_done() {
        let add = Action::Icon { id: "3".into(), title: "Новинка".into(), on: true };
        assert!(add.holds(&json!({"icons":[{"id":3}]})) && add.holds(&json!({"icons":["Новинка"]})) && !add.holds(&json!({"icons":[]})));
        assert!(Action::Display(false).holds(&json!({"display_in_showcase":0})));
        assert_eq!(add.request(), [("actions[icons][3]".to_string(), "1".to_string())]);
        assert!(pick_option(&[("1".into(), "Хит".into())], "9", "sticker").unwrap_err().hint.unwrap().contains("1=Хит"));
    }
}
