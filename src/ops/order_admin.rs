//! Orders in the admin panel.

use super::orders::CANCELLED;
use super::{Ctx, Op};
use crate::admin::edit::{self, Edit};
use crate::admin::form::Choice;
use crate::admin::kinds;
use crate::admin::orders::{self, Cancelled, Card, HANDLER, Order};
use crate::admin::{Form, Val};
use crate::error::{Result, bad_args, needs_confirm, not_found};
use crate::op;
use crate::schema::{Args, DRY, Param, T, lang_index, opt, req};
use crate::time::{is_day, today};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const GROUP: &str = "orders";
const STOCK_LINES: i64 = 20;
const STOCK_LINES_MAX: i64 = 100;
const TOP: usize = 10;
const ACCOUNTING: &str = "extra[catalog_use_residues_by_stock]";

const ORDER_ID: Param = opt("orderId", T::Int, "Order number. Give this or adminId");
const ADMIN_ID: Param = opt("adminId", T::Id, "Record id of the panel. It is not the order number");
const PROBES: Param = opt("maxProbes", T::Int, "Cards that the search by number can open. Default 40");
const ROWS: Param = opt("maxRows", T::Int, "Not used: the search does not read the list");
const VERIFY: Param = opt("verifyStock", T::Bool, "Default true: count the stock before and after");
const STOCK_LIMIT: Param = opt("stockCheckLimit", T::Int, "Lines to count. Default 20, at most 100");
const CONFIRM: Param = opt("confirm", T::Bool, "true to do what cannot be taken back");

const TITLES: &[Param] = &[opt("ua", T::Str, ""), opt("ru", T::Str, ""), opt("en", T::Str, ""), opt("pl", T::Str, ""), opt("ro", T::Str, "")];

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_order_resolve", "Order number to record id",
        "The panel addresses an order by a record id that is not the order number. Give one of them, get both. A cancelled order has no readable number.",
        "id замовлення заказа номер адмінці админке", [ORDER_ID, ADMIN_ID, PROBES, ROWS], resolve),
    op!(Read "horoshop_admin_order_get", "One order from the panel",
        "Recipient, delivery, payment, comments of the buyer and the manager, lines, totals and status. A cancelled order cannot be opened.",
        "деталі замовлення детали заказа отримувач получатель коментар комментарий склад замовлення", [ORDER_ID, ADMIN_ID, PROBES, ROWS], get),
    op!(Write "horoshop_admin_order_update", "Change the card of an order",
        "Changes the recipient, the delivery address, the payment method, the paid mark and the comment of the manager. Lines cannot be changed. No digits in the name. A save makes the login of this server the manager of the order.",
        "змінити замовлення изменить заказ отримувач получатель телефон адреса адрес спосіб оплати способ оплаты оплачено коментар",
        [
            req("adminId", T::Id, "Record id of the panel, from horoshop_admin_order_resolve"), opt("name", T::Str, "Recipient"), opt("phone", T::Str, ""), 
            opt("email", T::Str, ""),
            opt("city", T::Str, ""), opt("cityId", T::Id, "City id of the platform"), opt("address", T::Str, "Only for a delivery with an address field"),
            opt("managerComment", T::Str, ""), opt("paymentType", T::Id, "Payment method: its id or name from horoshop_payment_export"),
            opt("payed", T::Bool, "The payment mark"), DRY,
        ], update),
    op!(Destructive "horoshop_admin_order_status_change", "Change the status of an order in the panel",
        "The only way to cancel and return the goods to stock. Status 4 is final: it needs returnStock and confirm:true.",
        "скасувати замовлення отменить заказ повернути на склад вернуть на склад статус",
        [
            ORDER_ID, ADMIN_ID, req("status", T::Int, "1 new, 2 processing, 6 shipped, 3 delivered, 4 cancelled"),
            opt("returnStock", T::Bool, "Only with status 4, then required. true: the goods go back on stock"), CONFIRM, VERIFY, STOCK_LIMIT, PROBES, ROWS, DRY,
        ], status_change),
    op!(Destructive "horoshop_admin_order_delete", "Delete an order",
        "Deletes one order for good. A live order returns its goods to stock, a cancelled one does not. Needs confirm:true.",
        "видалити замовлення удалить заказ", [ORDER_ID, ADMIN_ID, VERIFY, STOCK_LIMIT, PROBES, ROWS, CONFIRM, DRY], delete),
    op!(Read "horoshop_admin_order_print_url", "Address to print a waybill",
        "The address of the panel that prints an existing Nova Poshta waybill. Open it in a browser with an admin login. It creates no waybill.",
        "друк накладної печать накладной маркування маркировка ттн",
        [req("adminIds", T::List(&T::Id), "Record ids of the panel, not order numbers"), req("format", T::Enum(&["marking", "marking100x100", "html"]), "marking and marking100x100: labels for the parcel. html: the waybill")], print_url),
    op!(Write "horoshop_admin_order_status_set", "Create or change an order status",
        "The names and flags of the order statuses. Without id it creates a status. The list: horoshop_orders_get_statuses.",
        "назва статусу название статуса створити статус",
        [
            opt("id", T::Id, "Status id. Omit to create"), opt("titles", T::Obj(TITLES), "Title by language. A new status needs ua"),
            opt("successful", T::Bool, "Counts as a sale"), opt("inReports", T::Bool, "Counts in reports"), opt("sortOrder", T::Int, ""), DRY,
        ], status_set),
    op!(Read "horoshop_admin_reports_dashboard", "Sales analytics",
        "Orders, money, average check, conversion and top products for any period in one fast request: much faster than reading the orders. Without dates: this week and the week before. Steps without events are left out.",
        "аналітика аналитика звіт отчет продажі продажи конверсія конверсия середній чек виручка выручка топ товарів скільки продав сколько продал",
        [
            opt("from", T::Str, "YYYY-MM-DD"), opt("to", T::Str, "YYYY-MM-DD. Default: today"),
            opt("compareFrom", T::Str, "Start of a second period to compare with"), opt("compareTo", T::Str, "Its end"),
            opt("by", T::Enum(&["hour", "day", "week", "month"]), "Step of the rows: hour is for one day, month for several months. Default: by the length of the period"),
            opt("top", T::Int, "Number of top products. Default 10"),
        ], dashboard),
];

/// The order as the public API knows it. None when the API does not answer.
async fn api_order(c: &Ctx, number: i64) -> Option<Option<Value>> {
    let v = c.api("orders/get", json!({ "ids": [number], "limit": 1 })).await.ok()?;
    Some(v["orders"].as_array().and_then(|l| l.iter().find(|o| o["order_id"].as_i64() == Some(number))).cloned())
}

struct Found {
    id: i64,
    number: Option<i64>,
    card: Card,
}

async fn find(c: &Ctx, number: i64, max_probes: Option<i64>) -> Result<Found> {
    let api = api_order(c, number).await;
    if matches!(api, Some(None)) {
        return Err(not_found(format!("There is no order {number}")));
    }
    let cancelled = match api.flatten().filter(|o| o["stat_status"].as_i64() == Some(CANCELLED)) {
        Some(_) => Some(Cancelled { newest: matches!(api_order(c, number + 1).await, Some(None)) }),
        None => None,
    };
    let (id, card) = c.admin().find_order(number, cancelled, max_probes).await?;
    Ok(Found { id, number: Some(number), card })
}

/// The order that the arguments name: by number or by record id.
async fn target(c: &Ctx, a: &Args) -> Result<Found> {
    match (a.int("orderId"), a.str("adminId")) {
        (Some(n), None) => find(c, n, a.int("maxProbes")).await,
        (None, Some(id)) => {
            let id = orders::record_id(id)?;
            let card = c.admin().order_card(id).await?;
            let number = match &card {
                Card::Open(o) => o.number,
                _ => None,
            };
            Ok(Found { id, number, card })
        }
        _ => Err(bad_args("Give orderId (the order number) or adminId (the record id), one of the two")),
    }
}

fn no_record(id: i64) -> crate::error::Error {
    not_found(format!("There is no order record {id}")).hint("horoshop_admin_order_resolve gives the record id of an order number")
}

const CANCELLED_NOTE: &str = "The order is cancelled: the panel does not open it. It can only be deleted";

fn open(found: Found) -> Result<Box<Order>> {
    match found.card {
        Card::Open(o) if o.number.is_some() => Ok(o),
        Card::Open(_) => Err(bad_args(format!("The record {} is an empty draft, not an order", found.id))),
        Card::Locked => Err(bad_args(CANCELLED_NOTE)),
        Card::Missing => Err(no_record(found.id)),
    }
}

async fn resolve(c: &Ctx, a: &Args) -> Result<Value> {
    let f = target(c, a).await?;
    let mut out = json!({ "adminId": f.id.to_string(), "orderId": f.number });
    match f.card {
        Card::Open(_) if f.number.is_none() => out["draft"] = json!(true),
        Card::Open(_) => {}
        Card::Locked => out["locked"] = json!(true),
        Card::Missing => return Err(no_record(f.id)),
    }
    Ok(out)
}

/// `Delivery[delivery_method][@instance.parameters.recipient.name]` → `recipient.name`.
fn delivery_key(name: &str) -> Option<&str> {
    let key = name.strip_prefix("Delivery[delivery_method][")?.strip_suffix(']')?;
    Some(key.strip_prefix("@instance.parameters.").unwrap_or(key))
}

fn show(o: &Order) -> Result<Value> {
    let form = o.form()?;
    let value = |n: &str| form.show(n).unwrap_or_default();
    let labelled = |n: &str| form.get(n).map(|v| json!({ "id": v, "title": form.label(n) }));
    let mut method = Map::new();
    for name in form.names() {
        // The parcel and the waybill settings are for the carrier, not for people.
        let Some(key) = delivery_key(name).filter(|k| !["parcel.", "payment.", "reverseDelivery.", "departure."].iter().any(|p| k.starts_with(p))) else {
            continue;
        };
        let v = value(name);
        if !v.is_empty() {
            method.insert(key.into(), json!(v));
        }
    }
    let statuses = o.statuses();
    let active = statuses.iter().find(|s| s.active);
    let lines: Vec<Value> =
        o.lines().iter().map(|l| json!({ "article": l.article, "title": l.title, "price": l.price, "quantity": l.quantity, "sum": l.sum })).collect();
    Ok(json!({
        "adminId": o.id.to_string(),
        "orderId": o.number,
        "status": active.map(|s| json!({ "code": s.code, "title": s.label })),
        "statuses": statuses.iter().map(|s| json!({ "code": s.code, "title": s.label })).collect::<Vec<_>>(),
        "recipient": {
            "name": value("Recipient[delivery_name]"), "phone": value("Recipient[delivery_phone]"), "email": value("Recipient[delivery_email]"),
            "city": value("Recipient[delivery_city]"), "cityId": value("Recipient[delivery_city_id]"), "userId": value("Recipient[user]"),
        },
        "comments": { "customer": o.customer_comment(), "manager": value("Recipient[admin_comment]") },
        "delivery": { "type": labelled("Delivery[delivery_type]"), "fields": method },
        "payment": { "type": labelled("AdminPayment[payment_type]"), "payed": value("AdminPayment[payed]") == "1" },
        "lines": lines,
        "totals": o.totals(),
    }))
}

async fn get(c: &Ctx, a: &Args) -> Result<Value> {
    let f = target(c, a).await?;
    match f.card {
        Card::Open(o) if o.number.is_some() => show(&o),
        Card::Open(o) => Ok(json!({ "adminId": o.id.to_string(), "draft": true, "note": "An empty draft row, not an order" })),
        Card::Locked => Ok(json!({ "adminId": f.id.to_string(), "orderId": f.number, "locked": true, "note": CANCELLED_NOTE })),
        Card::Missing => Err(no_record(f.id)),
    }
}

const PAYMENT: &str = "AdminPayment[payment_type]";

/// The parameters of an update and the fields of the card.
const CARD_FIELDS: &[(&str, &str)] = &[
    ("name", "Recipient[delivery_name]"),
    ("phone", "Recipient[delivery_phone]"),
    ("email", "Recipient[delivery_email]"),
    ("city", "Recipient[delivery_city]"),
    ("cityId", "Recipient[delivery_city_id]"),
    ("address", "Delivery[delivery_method][delivery_address]"),
    ("managerComment", "Recipient[admin_comment]"),
    ("paymentType", PAYMENT),
    ("payed", "AdminPayment[payed]"),
];

fn card_edit(a: &Args) -> Result<Edit> {
    let mut e = Edit::default();
    for &(param, field) in CARD_FIELDS {
        match param {
            "payed" => {
                if let Some(v) = a.bool(param) {
                    e.named(param, field, v);
                }
            }
            _ => {
                if let Some(v) = a.str(param) {
                    e.named(param, field, v);
                }
            }
        }
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change: give name, phone, email, city, cityId, address, managerComment, paymentType or payed"));
    }
    Ok(e)
}

/// What the panel would refuse. It saves a name with a digit all the same, so ask first.
fn check_card(a: &Args) -> Result<()> {
    if a.str("name").is_some_and(|n| n.chars().any(|c| c.is_ascii_digit())) {
        return Err(bad_args("The panel does not allow a digit in the name of the recipient"));
    }
    if a.str("email").is_some_and(|e| !e.contains('@')) {
        return Err(bad_args("Not an e-mail address. The panel cannot clear the e-mail of an order"));
    }
    Ok(())
}

/// A payment method that this order can have, by its id or its name. The panel takes an
/// unknown id in silence, so look for it in the choices of the card.
fn payment_method(form: &Form, wanted: &str) -> Result<Choice> {
    let methods = form.select_of(PAYMENT).map_or(&[][..], |s| &s.options);
    let is_it = |m: &&Choice| m.value == wanted.trim() || m.label.to_lowercase() == wanted.trim().to_lowercase();
    methods.iter().find(is_it).cloned().ok_or_else(|| {
        let all: Vec<String> = methods.iter().map(|m| format!("{} «{}»", m.value, m.label)).collect();
        bad_args(format!("This order cannot have the payment method «{wanted}»"))
            .hint(format!("It can have {}. A method that is off is not here: horoshop_admin_checkout_option_set turns it on", all.join(", ")))
    })
}

async fn update(c: &Ctx, a: &Args) -> Result<Value> {
    check_card(a)?;
    let mut e = card_edit(a)?;
    let id = orders::record_id(a.need("adminId")?)?;
    let order = open(Found { id, number: None, card: c.admin().order_card(id).await? })?;
    let mut form = order.form()?;
    if a.has("address") && !form.knows(CARD_FIELDS[5].1) {
        let fields: Vec<&str> = form.names().into_iter().filter_map(delivery_key).collect();
        return Err(bad_args("The delivery type of this order has no address field").hint(format!("Delivery fields of the order: {}", fields.join(", "))));
    }
    let payment = a.str("paymentType").map(|p| payment_method(&form, p)).transpose()?;
    let payment = payment.map(|new| (json!({ "from": form.label(PAYMENT), "to": new.label }), new.value));
    if let Some((_, id)) = &payment {
        e.set.iter_mut().filter(|(field, _)| field == PAYMENT).for_each(|(_, v)| *v = Val::One(id.clone()));
    }
    let plan = edit::plan(&mut form, &e)?;
    let mut out = if a.dry() || plan.is_empty() {
        plan.preview(&e)
    } else {
        let warning = c.admin().submit_order(&form).await?;
        let after = open(Found { id, number: None, card: c.admin().order_card(id).await? })?;
        let mut out = edit::report(&plan, &e, &after.form()?).map_err(|err| match &warning {
            Some(w) => err.hint(format!("The panel said: {w}")),
            None => err,
        })?;
        // The card never shows the stored e-mail, only the public API does.
        if let (Some(email), Some(n)) = (a.str("email"), order.number) {
            let stored = api_order(c, n).await.flatten().is_some_and(|o| o["delivery_email"].as_str() == Some(email));
            out.as_object_mut().map(|m| m.remove("notVisible"));
            out["saved"] = json!(stored);
            if !stored {
                out["note"] = json!("The store keeps another e-mail: the panel does not change the e-mail of this order");
            }
        }
        if let Some(w) = warning {
            out["panelWarning"] = json!(w);
        }
        if payment.is_some() {
            // Another method can have another fee.
            out["totals"] = after.totals();
        }
        out
    };
    if let Some((names, _)) = payment {
        out["payment"] = names;
    }
    out["dryRun"] = json!(a.dry());
    out["adminId"] = json!(id.to_string());
    out["orderId"] = json!(order.number);
    Ok(out)
}

/// Articles of the lines and how many of each the order has.
fn ordered(o: &Order) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for l in o.lines().into_iter().filter(|l| !l.article.is_empty()) {
        let n = l.quantity.parse().unwrap_or(0);
        match out.iter_mut().find(|(a, _)| *a == l.article) {
            Some((_, q)) => *q += n,
            None => out.push((l.article, n)),
        }
    }
    out
}

async fn accounting(c: &Ctx) -> Result<bool> {
    let t = c.admin().target(kinds::find("site_settings")?, "1", None).await?;
    Ok(c.admin().form(&t).await?.show(ACCOUNTING).is_some_and(|v| v == "1"))
}

async fn quantities(c: &Ctx, articles: &[String]) -> Result<HashMap<String, Value>> {
    let v = c.api("catalog/export", json!({ "expr": { "article": articles }, "limit": articles.len() })).await?;
    Ok(v["products"].as_array().into_iter().flatten().filter_map(|p| Some((p["article"].as_str()?.to_string(), p["quantity"].clone()))).collect())
}

/// The stock of the goods of an order before a write.
struct Stock {
    lines: Vec<(String, i64)>,
    skipped: usize,
    before: HashMap<String, Value>,
}

/// None when the caller does not want it, or when the store does not count stock.
async fn stock_before(c: &Ctx, a: &Args, order: &Order) -> Result<(Option<Stock>, Option<&'static str>)> {
    if a.bool("verifyStock") == Some(false) {
        return Ok((None, None));
    }
    if !accounting(c).await? {
        return Ok((None, Some("Stock accounting is off in this store, so there is no stock to count")));
    }
    let mut lines = ordered(order);
    let limit = a.int("stockCheckLimit").unwrap_or(STOCK_LINES).clamp(1, STOCK_LINES_MAX) as usize;
    let skipped = lines.len().saturating_sub(limit);
    lines.truncate(limit);
    if lines.is_empty() {
        return Ok((None, None));
    }
    let articles: Vec<String> = lines.iter().map(|l| l.0.clone()).collect();
    let before = quantities(c, &articles).await?;
    Ok((Some(Stock { lines, skipped, before }), None))
}

fn stock_rows(s: &Stock, after: &HashMap<String, Value>) -> Value {
    let get = |m: &HashMap<String, Value>, a: &str| m.get(a).cloned().unwrap_or(Value::Null);
    json!(s.lines.iter().map(|(a, n)| json!({ "article": a, "ordered": n, "before": get(&s.before, a), "after": get(after, a) })).collect::<Vec<_>>())
}

async fn add_stock(c: &Ctx, out: &mut Value, stock: Option<Stock>, note: Option<&str>) {
    if let Some(note) = note {
        out["stockNote"] = json!(note);
    }
    let Some(s) = stock else { return };
    let articles: Vec<String> = s.lines.iter().map(|l| l.0.clone()).collect();
    match quantities(c, &articles).await {
        Ok(after) => out["stock"] = stock_rows(&s, &after),
        Err(e) => out["stockNote"] = json!(format!("The write is done, but the stock cannot be read: {}", e.message)),
    }
    if s.skipped > 0 {
        out["stockNotCounted"] = json!(s.skipped);
    }
}

/// Checks the arguments of a status change before any request.
fn check_status(a: &Args, status: i64) -> Result<()> {
    if status != CANCELLED && a.has("returnStock") {
        return Err(bad_args("returnStock works only with status 4"));
    }
    if status == CANCELLED && !a.has("returnStock") {
        return Err(bad_args("Cancelling needs returnStock: true puts the goods back on stock, false leaves them written off"));
    }
    if status == CANCELLED && !a.dry() && !a.flag("confirm") {
        return Err(needs_confirm("Status 4 is final").hint("Pass confirm:true"));
    }
    Ok(())
}

async fn change_status(c: &Ctx, a: &Args, order: &Order, status: i64) -> Result<Value> {
    let (id, number) = (order.id, order.number);
    let statuses = order.statuses();
    let from = statuses.iter().find(|s| s.active).map(|s| json!({ "code": s.code, "title": s.label }));
    let Some(to) = statuses.iter().find(|s| s.code == status) else {
        let list: Vec<String> = statuses.iter().map(|s| format!("{} {}", s.code, s.label)).collect();
        return Err(bad_args(format!("The card has no button for status {status}")).hint(format!("Statuses: {}", list.join(", "))));
    };
    let mut out = json!({ "adminId": id.to_string(), "orderId": number, "from": from, "to": { "code": to.code, "title": to.label } });
    let back = a.bool("returnStock");
    if let Some(back) = back {
        out["returnStock"] = json!(back);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        out["lines"] = json!(ordered(order).iter().map(|(a, n)| json!({ "article": a, "quantity": n })).collect::<Vec<_>>());
        if status == CANCELLED {
            out["warning"] = json!(if back == Some(true) {
                "Status 4 is final. The goods go back on stock"
            } else {
                "Status 4 is final. The goods stay written off for good"
            });
            if !accounting(c).await? {
                out["stockNote"] = json!("Stock accounting is off in this store, so there is no stock to return");
            }
        }
        return Ok(out);
    }
    if to.active {
        out["saved"] = json!(true);
        out["note"] = json!("The order already has this status");
        return Ok(out);
    }
    let (stock, note) = if status == CANCELLED { stock_before(c, a, order).await? } else { (None, None) };
    c.admin().post_order_status(id, status, back).await?;
    let (card, api) = tokio::join!(c.admin().order_card(id), async {
        match number {
            Some(n) => api_order(c, n).await.flatten(),
            None => None,
        }
    });
    let saved = match card? {
        Card::Locked => status == CANCELLED,
        Card::Open(o) => o.statuses().iter().any(|s| s.active && s.code == status),
        Card::Missing => false,
    };
    out["saved"] = json!(saved);
    if let Some(o) = api {
        out["apiStatus"] = o["stat_status"].clone();
    }
    add_stock(c, &mut out, stock, note).await;
    Ok(out)
}

async fn status_change(c: &Ctx, a: &Args) -> Result<Value> {
    let status = a.int("status").unwrap_or(0);
    check_status(a, status)?;
    let order = open(target(c, a).await?)?;
    change_status(c, a, &order, status).await
}

/// Cancels an order and puts its goods back on stock.
pub async fn cancel_with_stock(c: &Ctx, number: i64) -> Result<Value> {
    let found = find(c, number, None).await?;
    if matches!(found.card, Card::Locked) {
        return Ok(json!({ "orderId": number, "saved": false, "note": "The order was cancelled before, the goods cannot be returned now" }));
    }
    let order = open(found)?;
    let args = json!({ "returnStock": true, "confirm": true, "dryRun": false });
    change_status(c, &Args(args.as_object().cloned().unwrap_or_default()), &order, CANCELLED).await
}

async fn delete(c: &Ctx, a: &Args) -> Result<Value> {
    if !a.dry() && !a.flag("confirm") {
        return Err(needs_confirm("Deleting an order is for good").hint("Pass confirm:true"));
    }
    let f = target(c, a).await?;
    let (id, number) = (f.id, f.number);
    let mut out = json!({ "dryRun": a.dry(), "adminId": id.to_string(), "orderId": number });
    let order = match &f.card {
        Card::Missing => {
            out["deleted"] = json!(false);
            out["alreadyGone"] = json!(true);
            return Ok(out);
        }
        Card::Locked => {
            out["cancelled"] = json!(true);
            None
        }
        Card::Open(o) => {
            out["draft"] = json!(o.number.is_none());
            Some(o)
        }
    };
    if a.dry() {
        out["willDelete"] = json!(true);
        if let Some(o) = order {
            out["lines"] = json!(ordered(o).iter().map(|(a, n)| json!({ "article": a, "quantity": n })).collect::<Vec<_>>());
        }
        out["warning"] = json!(if order.is_some() {
            "No way back. The goods of the order return to stock"
        } else {
            "No way back. A cancelled order returns nothing to stock"
        });
        return Ok(out);
    }
    let (stock, note) = match order {
        Some(o) if o.number.is_some() => stock_before(c, a, o).await?,
        _ => (None, None),
    };
    // Two steps, as the panel does it: the first removes the order and returns the goods, the second removes the row.
    let cart = [("load", "deleteOrderCart".to_string()), ("order_id", id.to_string()), ("checkcode", crate::admin::session::CHECKCODE.to_string())];
    let answer = c.admin().post_form("/adminLegacy/js/projectAjax.php", &cart).await?;
    let rows = [id.to_string()];
    let removed = c.admin().grid_delete(HANDLER, &rows, None, false).await;
    let (card, api) = tokio::join!(c.admin().order_card(id), async {
        match number {
            Some(n) => api_order(c, n).await,
            None => None,
        }
    });
    let gone = matches!(card?, Card::Missing);
    out["deleted"] = json!(gone);
    if let Some(found) = api {
        out["apiGone"] = json!(found.is_none());
    }
    if !gone {
        out["storeAnswer"] = json!(answer.message());
        removed?;
    }
    add_stock(c, &mut out, stock, note).await;
    Ok(out)
}

fn print_path(format: &str, ids: &[i64]) -> String {
    let ids: String = ids.iter().map(|id| format!("&orderIds%5B%5D={id}")).collect();
    format!("/adminOrder/printDeliveryTN?format={format}{ids}")
}

async fn print_url(c: &Ctx, a: &Args) -> Result<Value> {
    let ids = a.strs("adminIds").iter().map(|s| orders::record_id(s)).collect::<Result<Vec<_>>>()?;
    if ids.is_empty() {
        return Err(bad_args("adminIds is empty"));
    }
    Ok(json!({ "url": format!("{}{}", c.store().http.base(), print_path(a.need("format")?, &ids)) }))
}

fn status_edit(a: &Args) -> Result<Edit> {
    let mut e = Edit::default();
    for (lang, title) in a.obj("titles").unwrap_or_default().0 {
        let field = format!("names[i18n][{}][title]", lang_index(&lang)?);
        e.named(format!("title.{lang}"), field, title.as_str().unwrap_or_default());
    }
    for (param, field) in [("successful", "names[is_successful]"), ("inReports", "names[include_in_reports]")] {
        if let Some(v) = a.bool(param) {
            e.named(param, field, v);
        }
    }
    if let Some(n) = a.int("sortOrder") {
        e.named("sortOrder", "names[sortorder]", n.to_string());
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change: give titles, successful, inReports or sortOrder"));
    }
    Ok(e)
}

async fn status_set(c: &Ctx, a: &Args) -> Result<Value> {
    let e = status_edit(a)?;
    let kind = kinds::find("order_statuses")?;
    match a.str("id") {
        None => {
            if a.obj("titles").is_none_or(|t| t.str("ua").is_none_or(str::is_empty)) {
                return Err(bad_args("A new status needs titles.ua"));
            }
            c.admin().create(kind, None, &e, a.dry()).await
        }
        Some(id) => {
            let t = c.admin().target(kind, &orders::record_id(id)?.to_string(), None).await?;
            let mut out = c.admin().edit(&t, &e, a.dry()).await?;
            out["id"] = json!(id);
            Ok(out)
        }
    }
}

/// The reports of one period, short. `reports` is `[{name, metrics, data, filters}]`.
fn period(reports: &[&Value], top: usize) -> Value {
    let report = |name: &str| reports.iter().find(|r| r["name"] == name);
    let step = report("orders").map(|r| r["detailing"]["name"].clone()).unwrap_or_default();
    let metrics = |name: &str| -> Value {
        let map = report(name).and_then(|r| r["metrics"].as_object());
        // The panel divides by the number of steps, so «per day» is true only when a step is a day.
        let known = map.into_iter().flatten().filter(|(k, _)| step == "daily" || !k.ends_with("PerDay"));
        Value::Object(known.map(|(k, m)| (k.clone(), m["value"].clone())).collect())
    };
    let rows = |name: &str| report(name).and_then(|r| r["data"].as_array()).into_iter().flatten();
    let take = |row: &Value, keys: &[&str]| -> Map<String, Value> { keys.iter().filter_map(|k| Some((k.to_string(), row.get(*k)?.clone()))).collect() };
    let steps = |name: &str, keys: &[&str]| -> Vec<Value> {
        let one = |row: &Value| {
            let mut m = take(row, keys);
            if m.values().all(|v| v.as_f64() == Some(0.0)) {
                return None;
            }
            // An hour is a part of a day, all other steps start with a day.
            let day = row["fromDate"].as_str().map(|d| d.strip_suffix(" 00:00:00").unwrap_or(d));
            m.insert("from".into(), json!(day));
            Some(Value::Object(m))
        };
        rows(name).filter_map(one).collect()
    };
    let products = |name: &str| -> Vec<Value> {
        // A period without sales has one empty row.
        rows(name)
            .filter(|r| r["article"] != "")
            .take(top)
            .map(|r| Value::Object(take(r, &["article", "title", "ordersQuantity", "productQuantity", "quantity", "sum"])))
            .collect()
    };
    let range = report("orders").map(|r| r["filters"]["dateRange"]["condition"].clone()).unwrap_or_default();
    let day = |k: &str| range[k].as_str().and_then(|d| d.get(..10)).map(String::from);
    json!({
        "from": day("from"), "to": day("to"),
        "orders": metrics("orders"),
        "conversion": metrics("conversion"),
        "topProducts": products("topProducts"),
        "topFavorites": products("topFavorites"),
        "step": step,
        "ordersRows": steps("orders", &["quantity", "sum", "averageCheck"]),
        "conversionRows": steps("conversion", &["visitors", "created", "started", "completed", "delivered"]),
    })
}

const REPORTS: [(&str, Option<&str>); 4] = [("orders", None), ("conversion", None), ("topProducts", Some("sum")), ("topFavorites", Some("quantity"))];

/// The question of the panel for one period: each report with its filter, order and step.
fn questions(from: &str, to: &str, step: Option<&str>) -> Value {
    let range = json!({ "type": "dateRange", "fieldName": "fromDate", "condition": { "from": format!("{from} 00:00:00"), "to": format!("{to} 23:59:59") } });
    let one = |(name, sort): (&str, Option<&str>)| {
        let sorter = sort.map(|s| json!({ "sorterBy": s, "order": "DESC" }));
        // A list of products has no steps.
        let step = if sort.is_some() { None } else { step };
        (name.to_string(), json!({ "reportName": name, "filters": { "dateRange": range }, "sorter": sorter, "detailing": step }))
    };
    Value::Object(REPORTS.into_iter().map(one).collect())
}

fn days(from: &str, to: &str) -> Result<()> {
    if let Some(bad) = [from, to].into_iter().find(|d| !is_day(d)) {
        return Err(bad_args(format!("«{bad}» is not a day like 2026-01-31")));
    }
    if from > to {
        return Err(bad_args(format!("The period starts on {from} and ends before it, on {to}")));
    }
    Ok(())
}

async fn dashboard(c: &Ctx, a: &Args) -> Result<Value> {
    let top = a.int("top").map_or(TOP, |n| n.clamp(1, 100) as usize);
    let Some(from) = a.str("from") else {
        if ["to", "by", "compareFrom", "compareTo"].iter().any(|k| a.has(k)) {
            return Err(bad_args("Give `from` too"));
        }
        return this_week(c, top).await;
    };
    let today = today();
    let to = a.str("to").unwrap_or(&today);
    days(from, to)?;
    let step = a.str("by").map(|b| match b {
        "hour" => "hourly",
        "day" => "daily",
        "week" => "weekly",
        _ => "monthly",
    });
    let compare = match (a.str("compareFrom"), a.str("compareTo")) {
        (Some(f), Some(t)) => {
            days(f, t)?;
            questions(f, t, step)
        }
        (None, None) => json!({}),
        _ => return Err(bad_args("Give compareFrom and compareTo together")),
    };
    let body = json!({ "masterRawConfigs": questions(from, to, step), "comparisonRawConfigs": compare });
    let r = c.admin().post_json("/reports/create-reports", &body).await?.done("Analytics of this store")?.response;
    let list = |v: &'static str| -> Vec<&Value> { r[v].as_object().into_iter().flat_map(|m| m.values()).collect() };
    let now = list("reports");
    if now.is_empty() {
        return Err(not_found("This store has no analytics. It can be a matter of the tariff"));
    }
    let mut out = period(&now, top);
    let before = list("comparisonReports");
    if !before.is_empty() {
        out["compare"] = period(&before, top);
    }
    if let (Some(want), Some(got)) = (step, out["step"].as_str())
        && want != got
    {
        out["warning"] = json!(format!("The panel does not give {want} rows for this period. These rows are {got}"));
    }
    Ok(out)
}

/// The first page of the analytics as the panel shows it: two weeks.
async fn this_week(c: &Ctx, top: usize) -> Result<Value> {
    let data = c.admin().get_json("/reports/dashboard/data").await?.done("Analytics of this store")?.response["data"].take();
    let list = |k: &str| data[k].as_array().map(|l| l.iter().collect::<Vec<_>>());
    let Some(now) = list("masterReports") else {
        return Err(not_found("This store has no analytics. It can be a matter of the tariff"));
    };
    let mut out = period(&now, top);
    out["compare"] = period(&list("comparisonReports").unwrap_or_default(), top);
    out["currency"] = json!(data["reportsMetadata"]["currency"]["abbr"].as_str().map(str::trim));
    out["updatedAt"] = data["reportsMetadata"]["actualDateOfReports"].clone();
    out["collectedSince"] = data["startedReportingDate"].clone();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn a_cancel_needs_a_decision_about_the_stock() {
        assert!(check_status(&args(json!({})), 4).is_err());
        assert!(check_status(&args(json!({"returnStock":true,"dryRun":false})), 4).unwrap_err().message.contains("final"));
        assert!(check_status(&args(json!({"returnStock":false,"dryRun":false,"confirm":true})), 4).is_ok());
        assert!(check_status(&args(json!({"returnStock":true})), 4).is_ok());
        assert!(check_status(&args(json!({"returnStock":true})), 2).is_err());
    }

    #[test]
    fn an_update_takes_only_the_given_fields() {
        let e = card_edit(&args(json!({"name":"Тест","payed":false}))).unwrap();
        assert_eq!(e.set.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Recipient[delivery_name]", "AdminPayment[payed]"]);
        assert!(card_edit(&args(json!({"adminId":"1"}))).is_err());
        assert_eq!(delivery_key("Delivery[delivery_method][@instance.parameters.recipient.name]"), Some("recipient.name"));
        assert_eq!(delivery_key("Delivery[delivery_type]"), None);
    }

    #[test]
    fn a_payment_method_is_an_id_or_a_name_that_the_order_can_have() {
        let f = Form::fragment(
            r#"<select name="AdminPayment[payment_type]"><option value="12" selected>Безготівковий розрахунок</option><option value="13">Готівкою</option></select>"#,
        );
        for wanted in ["13", " готівкою "] {
            assert_eq!(payment_method(&f, wanted).unwrap().value, "13", "«{wanted}»");
        }
        for wanted in ["99", "", "Готів"] {
            assert!(payment_method(&f, wanted).unwrap_err().hint.unwrap().contains("13 «Готівкою»"), "«{wanted}»");
        }
    }

    #[test]
    fn the_print_address_has_every_order() {
        assert_eq!(print_path("html", &[7, 8]), "/adminOrder/printDeliveryTN?format=html&orderIds%5B%5D=7&orderIds%5B%5D=8");
    }

    #[test]
    fn a_status_is_set_by_language() {
        let e = status_edit(&args(json!({"titles":{"ua":"Нове","ru":"Новый"},"successful":true}))).unwrap();
        let mut fields: Vec<&str> = e.set.iter().map(|(n, _)| n.as_str()).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["names[i18n][1][title]", "names[i18n][3][title]", "names[is_successful]"]);
    }

    #[test]
    fn a_period_is_short_and_has_only_the_steps_with_events() {
        let (orders, top) = (
            json!({"name":"orders","metrics":{"totalSum":{"value":10}},"filters":{"dateRange":{"condition":{"from":"2026-01-05 00:00:00","to":"2026-01-11 23:59:59"}}},
             "detailing":{"name":"daily"},
             "data":[{"fromDate":"2026-01-05 00:00:00","sum":10,"quantity":1,"averageCheck":10},{"fromDate":"2026-01-06 00:00:00","sum":0,"quantity":0,"averageCheck":0}]}),
            json!({"name":"topProducts","metrics":[],"data":[{"fromDate":"2026-01-05 00:00:00","article":"A","title":"T","sum":10,"image":"/x.jpg"},{"article":"B"}]}),
        );
        let v = period(&[&orders, &top], 1);
        assert_eq!((&v["from"], &v["to"], &v["orders"]["totalSum"], &v["step"]), (&json!("2026-01-05"), &json!("2026-01-11"), &json!(10), &json!("daily")));
        assert_eq!(v["ordersRows"], json!([{"quantity":1,"sum":10,"averageCheck":10,"from":"2026-01-05"}]));
        assert_eq!(v["topProducts"], json!([{"article":"A","title":"T","sum":10}]));
    }

    #[test]
    fn an_average_for_a_day_needs_steps_of_a_day() {
        // The panel divides 139 orders by 12 months and calls it «per day».
        let of = |step: &str| {
            let r = json!({"name":"orders","metrics":{"totalOrders":{"value":139},"ordersPerDay":{"value":11.58}},"filters":{},"detailing":{"name":step},"data":[]});
            period(&[&r], 1)["orders"].clone()
        };
        assert_eq!(of("monthly"), json!({"totalOrders":139}));
        assert_eq!(of("daily"), json!({"totalOrders":139,"ordersPerDay":11.58}));
    }

    #[test]
    fn a_period_has_two_real_days_in_order() {
        assert!(days("2026-01-01", "2026-01-01").is_ok());
        assert!(days("2026-02-01", "2026-01-31").is_err() && days("2026-02-30", "2026-03-01").is_err());
        let q = questions("2026-01-01", "2026-01-31", Some("weekly"));
        assert_eq!(q["orders"]["filters"]["dateRange"]["condition"], json!({"from":"2026-01-01 00:00:00","to":"2026-01-31 23:59:59"}));
        assert_eq!((&q["orders"]["detailing"], &q["topProducts"]["detailing"]), (&json!("weekly"), &Value::Null));
    }
}
