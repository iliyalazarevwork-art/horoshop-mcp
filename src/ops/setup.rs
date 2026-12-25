//! Stores and access.

use super::{Ctx, Op, catalog, orders};
use crate::access::{Level, Section};
use crate::config::StoreConf;
use crate::error::{Result, bad_args};
use crate::net::Req;
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use crate::store::Store;
use futures_util::future::join_all;
use serde_json::{Value, json};
use std::time::Instant;

const GROUP: &str = "setup";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_list_stores", "Stores", "The configured stores: name, address and what this server may do there. Never shows logins.",
        "магазини магазины список", [], list_stores),
    op!(Read "horoshop_check_auth", "Check the access",
        "Checks the public API and the admin panel of a store. Without `store` it checks every store.",
        "перевірити доступ проверить доступ логін вхід вход пароль", [opt("store", T::Str, "Store name")], check_auth),
];

/// Direct access to the public API.
pub mod direct {
    use super::*;
    const GROUP: &str = "api";

    pub const OPS: &[Op] = &[
        op!(Read "horoshop_auth", "Get an API token", "Gets a token for the public API and keeps it. The answer never contains the token.",
            "токен авторизація", [opt("force_refresh", T::Bool, "Log in again also when the token is alive")], auth)
        .touches(&[]),
        op!(Destructive "horoshop_call_api", "Call an API function",
            "Calls any function of the public API by its name, for functions that have no operation here. Functions that change data show the plan first.",
            "довільний виклик произвольный вызов функция апи",
            [req("function_name", T::Str, "e.g. catalog/export"), opt("params", T::Map, "Parameters without the token"), DRY], call_api)
        .reach(section_of, Section::EACH)
        .need(right_of, Level::FULL),
    ];
}

async fn list_stores(c: &Ctx, _: &Args) -> Result<Value> {
    let default = c.hub.default_store();
    let one = |s: &&StoreConf| json!({ "name": s.name, "url": s.base, "default": default == Some(s.name.as_str()), "access": c.hub.rights(s).to_string() });
    let stores: Vec<Value> = c.hub.stores().iter().map(one).collect();
    if stores.is_empty() {
        return Ok(json!({ "stores": [], "how": format!("No store in {}. A person runs in a terminal: horoshop-mcp login", c.hub.source) }));
    }
    Ok(json!({ "stores": stores }))
}

async fn check_auth(c: &Ctx, a: &Args) -> Result<Value> {
    let names: Vec<String> = match a.str("store") {
        Some(s) => vec![s.to_string()],
        None => c.hub.stores().iter().map(|s| s.name.clone()).collect(),
    };
    if names.is_empty() {
        return list_stores(c, a).await;
    }
    let checks = names.iter().map(|n| async move {
        let s = c.hub.open_store(Some(n))?;
        Ok(check_one(&s).await)
    });
    Ok(json!({ "stores": join_all(checks).await.into_iter().collect::<Result<Vec<_>>>()? }))
}

async fn check_one(s: &Store) -> Value {
    let timed = |start: Instant, r: Result<Value>| match r {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v["ms"] = json!(start.elapsed().as_millis() as u64);
            v
        }
        Err(e) => {
            let mut v = e.to_json();
            v["ok"] = json!(false);
            v
        }
    };
    let api = async {
        let t = Instant::now();
        timed(t, s.api.call("currency/export", json!({ "iso": ["UAH"] })).await.map(|_| json!({})))
    };
    let admin = async {
        let t = Instant::now();
        let who = async {
            let v = s.admin.core(Req::get_json("/core-api/admin/security/logged_user")).await?;
            Ok(json!({ "role": v["user"]["role"] }))
        };
        timed(t, who.await)
    };
    let (api, admin) = tokio::join!(api, admin);
    json!({ "store": s.name, "api": api, "adminPanel": admin })
}

async fn auth(c: &Ctx, a: &Args) -> Result<Value> {
    if a.flag("force_refresh") {
        c.store().api.check().await?;
    } else {
        c.api("currency/export", json!({ "iso": ["UAH"] })).await?;
    }
    Ok(json!({ "authenticated": true, "note": "Every call uses the token by itself" }))
}

/// Functions that only read end with one of these.
fn only_reads(func: &str) -> bool {
    let last = func.trim_matches('/').rsplit('/').next().unwrap_or("");
    last.starts_with("export") || last.starts_with("get") || last == "auth"
}

/// The right that a function needs. One that nobody knows can also delete.
fn right_of(a: &Args) -> Level {
    match function_of(a).unwrap_or("").to_lowercase().as_str() {
        f if only_reads(f) => Level::READ,
        "catalog/import" | "catalog/processimages" if catalog::removes_photos(a.get("params").unwrap_or(&Value::Null)) => Level::FULL,
        "catalog/import" | "catalog/processimages" | "productset/import" | "orders/update" | "users/import" => Level::WRITE_ONLY,
        // The store sends the data of every event to that address.
        "hooks/subscribe" => Level::WRITE,
        _ => Level::FULL,
    }
}

fn function_of(a: &Args) -> Result<&str> {
    let func = match a.need("function_name")?.trim_matches('/').trim_start_matches("api/") {
        // Names from another server that the store does not have.
        "orders/export" => "orders/get",
        "catalog/get" => "catalog/export",
        "orders/status" => "orders/get_available_statuses",
        "auth" => return Err(bad_args("Use horoshop_auth: this server keeps the token to itself")),
        f => f,
    };
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_');
    if func.is_empty() || !func.chars().all(ok) {
        return Err(bad_args(format!("«{func}» is not a function name")));
    }
    Ok(func)
}

/// The start of the name says whose data it is. A function that nobody knows can be anything.
fn section_of(a: &Args) -> Result<&'static [Section]> {
    Ok(match function_of(a)?.split('/').next().unwrap_or("") {
        "orders" => &[Section::Orders],
        "users" | "customer-groups" | "price-levels" => &[Section::Customers],
        "catalog" | "icons" | "productSet" => &[Section::Products],
        "pages" => &[Section::Content],
        "payment" | "delivery" | "currency" => &[Section::Settings],
        _ => Section::ALL,
    })
}

async fn call_api(c: &Ctx, a: &Args) -> Result<Value> {
    let func = function_of(a)?;
    let params = a.get("params").cloned().unwrap_or_else(|| json!({}));
    if !only_reads(func) && a.dry() {
        return Ok(orders::will_send(func, &params));
    }
    let out = c.store().api.call(func, params).await?;
    Ok(json!({ "status": out.status, "response": out.response }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_that_writes_is_known_by_its_name() {
        for f in ["catalog/export", "orders/get", "orders/get_available_statuses", "payment/exportMethods"] {
            assert!(only_reads(f), "{f}");
        }
        for f in ["catalog/import", "orders/update", "hooks/subscribe", "productSet/remove", "catalog/processImages"] {
            assert!(!only_reads(f), "{f}");
        }
    }

    #[test]
    fn a_direct_call_needs_the_same_right_as_the_tool_for_that_work() {
        let right = |func: &str, params: Value| right_of(&Args(json!({ "function_name": func, "params": params }).as_object().unwrap().clone()));
        for (func, params, need) in [
            ("catalog/export", json!({}), Level::READ),
            ("catalog/import", json!({"products": [{"article": "1", "images": {"override": false, "links": []}}]}), Level::WRITE_ONLY),
            ("catalog/import", json!({"products": [{"article": "1", "price": 5}]}), Level::WRITE_ONLY),
            // The store cleans the gallery unless `override` is a real no.
            ("catalog/import", json!({"products": [{"article": "1"}, {"article": "2", "images": {"links": ["https://x.ua/1.jpg"]}}]}), Level::FULL),
            ("catalog/import", json!({"products": [{"article": "1", "gallery_common": {"override": "false"}}]}), Level::FULL),
            ("catalog/processImages", json!({}), Level::WRITE_ONLY),
            ("Catalog/processImages/", json!({"removePrevImages": "true"}), Level::FULL),
            ("hooks/subscribe", json!({}), Level::WRITE),
            ("hooks/unSubscribe", json!({}), Level::FULL),
            ("productSet/remove", json!({}), Level::FULL),
            ("something/new", json!({}), Level::FULL),
        ] {
            assert_eq!(right(func, params.clone()), need, "{func} {params}");
        }
    }
}
