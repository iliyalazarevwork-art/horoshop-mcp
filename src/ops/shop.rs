//! Customers, payment, delivery, currencies and webhooks through the public API.

use super::orders::will_send;
use super::{Ctx, Op};
use crate::access::Level;
use crate::access::Section::{self, Customers, Orders, Settings};
use crate::error::{Result, bad_args};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use serde_json::{Value, json};

const GROUP: &str = "customers";
const DATE: &str = "Registration date YYYY-MM-DD";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_users_export", "Customers", "Registered customers, the newest first. Most buyers order without an account: they are only in the orders.",
        "покупці покупатели клієнти клиенты користувачі пользователи",
        [opt("from", T::Str, DATE), opt("to", T::Str, DATE), opt("offset", T::Int, ""), opt("limit", T::Int, "Default 50")], users_export),
    op!(Write "horoshop_users_import", "Create or change customers", "Creates customers or changes the ones with the same e-mail.",
        "додати покупця добавить клиента імпорт импорт",
        [req("users", T::List(&T::Map), "title and email are required. Also phone, country, city, address, note, newsletter_subscription 0|1, discount_card{discount,active,date_limit,status}; B2B: customer_group_id, balance, balance_currency, manager_id, site_link, company, role"), DRY], users_import),
    op!(Read "horoshop_customer_groups_export", "Customer groups", "Customer groups: price level, visible products, payment and delivery methods.",
        "групи покупців группы покупателей опт b2b", [], customer_groups),
    op!(Read "horoshop_price_levels_export", "Price levels", "Price levels: retail, wholesale and others.",
        "рівні цін уровни цен типи цін опт", [], price_levels),
];

pub mod checkout {
    use super::*;
    const GROUP: &str = "checkout";

    pub const OPS: &[Op] = &[
        op!(Read "horoshop_payment_export", "Payment methods of the store", "The payment methods of the store. The ids are `payment_type.id` of the orders.",
            "оплата способи оплати способы", [], "payment/export"),
        op!(Read "horoshop_payment_methods", "Payment systems", "The payment systems that Horoshop supports: LiqPay, WayForPay, monobank and others.",
            "платіжні системи платёжные эквайринг", [], "payment/exportMethods"),
        op!(Read "horoshop_delivery_export", "Delivery methods of the store", "The delivery methods of the store: price rules and allowed payment methods. The ids are `delivery_type.id` of the orders.",
            "доставка способи доставки нова пошта", [], "delivery/export"),
        op!(Read "horoshop_delivery_types", "Delivery types", "The delivery types that Horoshop supports.", "типи доставки типы", [], "delivery/exportTypes"),
        op!(Read "horoshop_currency_export", "Currencies", "Currencies and exchange rates.", "валюти валюты курс",
            [opt("iso", T::List(&T::Str), "Codes, e.g. UAH, USD"), opt("ids", T::List(&T::Int), "Currency ids"), opt("enabledOnly", T::Bool, "Default true. When it is set, iso does not work")], currency),
    ];
}

pub mod hooks {
    use super::*;
    const GROUP: &str = "webhooks";

    pub const OPS: &[Op] = &[
        op!(Write "horoshop_hooks_subscribe", "Subscribe to an event", "The store sends each event to your address. Up to 5 addresses for one event. Delivery takes about 5 minutes. Needs the plan Pro or higher.",
            "вебхук підписатися подписаться подія событие",
            [
                req("event", T::Enum(&["order_created", "order_paid", "order_update", "user_signup", "user_update", "request_call_me", "comments_created"]), "What the store tells about"),
                req("target_url", T::Str, "Your https address"), DRY,
            ], subscribe)
            .reach(event_sections, &[&[Settings, Orders], &[Settings, Customers]])
            // The store sends the data of every event to that address.
            .need(|_| Level::WRITE, Level::WRITE),
        op!(Delete "horoshop_hooks_unsubscribe", "Remove a webhook", "Removes one webhook. The list of webhooks: horoshop_admin_list with entity webhook_subscribers.",
            "вебхук відписатися отписаться", [req("id", T::Int, "Id of the subscription"), req("target_url", T::Str, "Its address"), DRY], unsubscribe)
            // The id of a webhook does not say its event.
            .touches(&[Settings, Orders, Customers]),
    ];
}

async fn users_export(c: &Ctx, a: &Args) -> Result<Value> {
    let mut p = a.0.clone();
    let limit = a.int("limit").unwrap_or(50).clamp(1, 1000);
    p.insert("limit".into(), json!(limit));
    let mut out = c.api("users/export", Value::Object(p)).await?;
    if !out.is_object() {
        out = json!({ "users": [] });
    }
    if out["users"].as_array().map_or(0, Vec::len) as i64 == limit {
        out["nextOffset"] = json!(a.int("offset").unwrap_or(0) + limit);
    }
    if let Some(list) = out["users"].as_array_mut() {
        c.lean(list);
    }
    Ok(out)
}

/// The log of an import: only what the store did not accept, and the count of the rest.
pub fn import_report(log: &Value, key: &str) -> Value {
    let items = log["log"].as_array().or_else(|| log.as_array());
    let (mut good, mut problems) = (0, Vec::new());
    for it in items.into_iter().flatten() {
        let bad: Vec<Value> = it["info"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| !matches!(&m["code"], Value::Null) && m["code"] != 0 && m["code"] != "0")
            .map(|m| json!({ "code": m["code"], "message": m["message"] }))
            .collect();
        if bad.is_empty() {
            good += 1;
        } else {
            problems.push(json!({ key: it[key], "messages": bad }));
        }
    }
    let mut out = json!({ "saved": problems.is_empty(), "accepted": good });
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    out
}

async fn users_import(c: &Ctx, a: &Args) -> Result<Value> {
    let users = a.list("users");
    let has = |u: &Value, k: &str| u[k].as_str().is_some_and(|s| !s.trim().is_empty());
    if users.is_empty() || users.iter().any(|u| !has(u, "email") || !has(u, "title")) {
        return Err(bad_args("Each customer needs title and email"));
    }
    let p = json!({ "users": users });
    if a.dry() {
        return Ok(will_send("users/import", &p));
    }
    Ok(import_report(&c.api("users/import", p).await?, "email"))
}

/// The public API has these lists only with the B2B module. The panel always has them.
async fn customer_groups(c: &Ctx, _: &Args) -> Result<Value> {
    c.api("customer-groups/export", json!({})).await.map_err(|e| e.hint("Without the B2B module: horoshop_admin_list with entity customer_groups"))
}

async fn price_levels(c: &Ctx, _: &Args) -> Result<Value> {
    c.api("price-levels/export", json!({})).await.map_err(|e| e.hint("Without the B2B module: horoshop_admin_list with entity price_levels"))
}

async fn currency(c: &Ctx, a: &Args) -> Result<Value> {
    let mut p = json!({});
    for (from, to) in [("iso", "iso"), ("ids", "id"), ("enabledOnly", "enabledOnly")] {
        if let Some(v) = a.get(from) {
            p[to] = v.clone();
        }
    }
    c.api("currency/export", p).await
}

fn https(url: &str) -> Result<()> {
    if url.starts_with("https://") || url.starts_with("http://") { Ok(()) } else { Err(bad_args("target_url is a full address: https://…")) }
}

/// A webhook sends the data of its event out of the store, so it needs that section too.
fn event_sections(a: &Args) -> Result<&'static [Section]> {
    Ok(match a.str("event") {
        None => &[Settings],
        Some(e) if e.starts_with("order_") => &[Settings, Orders],
        Some(_) => &[Settings, Customers],
    })
}

async fn subscribe(c: &Ctx, a: &Args) -> Result<Value> {
    https(a.need("target_url")?)?;
    let p = json!({ "event": a.need("event")?, "target_url": a.need("target_url")? });
    if a.dry() {
        return Ok(will_send("hooks/subscribe", &p));
    }
    c.api("hooks/subscribe", p).await
}

async fn unsubscribe(c: &Ctx, a: &Args) -> Result<Value> {
    let p = json!({ "id": a.int("id"), "target_url": a.need("target_url")? });
    if a.dry() {
        return Ok(will_send("hooks/unSubscribe", &p));
    }
    c.api("hooks/unSubscribe", p).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_webhook_needs_the_section_of_its_event() {
        let of = |event: &str| event_sections(&Args(json!({ "event": event }).as_object().unwrap().clone())).unwrap();
        assert_eq!((of("order_paid"), of("user_signup")), (&[Settings, Orders][..], &[Settings, Customers][..]));
    }

    #[test]
    fn an_import_log_shows_only_the_problems() {
        let log = json!({"log":[{"email":"a@b.c","info":[{"code":0,"message":"ok"}]},{"email":"x","info":[{"code":2,"message":"bad e-mail"}]}]});
        let r = import_report(&log, "email");
        assert_eq!((r["accepted"].clone(), r["saved"].clone()), (json!(1), json!(false)));
        assert_eq!(r["problems"], json!([{"email":"x","messages":[{"code":2,"message":"bad e-mail"}]}]));
    }
}
