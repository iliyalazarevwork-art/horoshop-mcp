//! Orders through the public API.

use super::{Ctx, Op, order_admin};
use crate::error::{Result, bad_args, needs_confirm, not_found};
use crate::op;
use crate::schema::{Args, DRY, Param, T, opt, req};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const GROUP: &str = "orders";

pub const CANCELLED: i64 = 4;
const STATUS: &str = "1 new, 2 processing, 3 delivered, 4 cancelled, 6 shipped. All of them: horoshop_orders_get_statuses";
const DATE: &str = "YYYY-MM-DD, time HH:MM:SS is optional";
const RETURN: Param = opt("returnStock", T::Bool, "Only with status 4, then required. true: the goods go back on stock");

const ORDER_PATCH: &[Param] = &[
    req("order_id", T::Int, "Order number"),
    opt("status", T::Int, STATUS),
    opt("tracking_code", T::Str, "Waybill number"),
    opt("payed", T::IntEnum(&[0, 1]), "1 paid, 0 not paid"),
];

const FILTERS: &[Param] = &[
    opt("from", T::Str, DATE),
    opt("to", T::Str, DATE),
    opt("ids", T::Many(&T::Int), "Order numbers"),
    opt("status", T::Many(&T::Int), STATUS),
    opt("additionalData", T::Bool, "Adds the id of the post office"),
    opt("offset", T::Int, ""),
    opt("limit", T::Int, "Default 20"),
];

pub const OPS: &[Op] = &[
    Op {
        params: FILTERS,
        ..op!(Read "horoshop_orders_get", "Orders",
            "Orders, the newest first. `total_sum` is the money for the goods after discounts, without delivery. \
             `user` is not a customer: group by phone. Empty `analytics` means an unknown source, not a direct visit. \
             Comments and the edit history are in horoshop_admin_order_get.",
            "замовлення заказы продажі продажи за період за период utm ттн накладна", [], orders_get)
    },
    op!(Read "horoshop_orders_get_statuses", "Order statuses",
        "The order statuses of this store: id, title, and whether the status counts as a sale.",
        "статуси замовлень статусы заказов", [], "orders/get_available_statuses"),
    op!(Destructive "horoshop_orders_update", "Change orders",
        "Changes the status, the payment mark or the waybill of several orders. Status 4 (cancelled) is final: \
         nobody can return the goods to stock later, so say returnStock with it.",
        "змінити статус замовлення изменить статус заказа ттн оплачено скасувати отменить",
        [req("orders", T::List(&T::Obj(ORDER_PATCH)), "What to change in each order"), RETURN, DRY], orders_update),
    op!(Read "horoshop_list_orders", "Orders (short form)", "The same as horoshop_orders_get, with the filters in one object.",
        "замовлення заказы список", [opt("filters", T::Obj(FILTERS), "The same as in horoshop_orders_get")], list_orders),
    op!(Read "horoshop_get_order", "One order", "One order by its number, as in horoshop_orders_get.",
        "одне замовлення один заказ за номером по номеру", [req("order_id", T::Int, "Order number")], get_order),
    op!(Destructive "horoshop_update_order_status", "Change the status of one order", "Sets the status of one order. Status 4 (cancelled) is final and needs returnStock.",
        "змінити статус изменить статус заказа",
        [req("order_id", T::Int, "Order number"), req("status_id", T::Int, STATUS), RETURN, DRY], update_status),
];

/// The plan of a call that has no «was» to compare with.
pub fn will_send(func: &str, params: &Value) -> Value {
    json!({ "dryRun": true, "willSend": { "function": func, "params": params } })
}

/// Copies the named arguments that the caller gave.
pub fn some(a: &Args, names: &[&str]) -> Map<String, Value> {
    names.iter().filter_map(|n| Some((n.to_string(), a.get(n)?.clone()))).collect()
}

async fn orders_get(c: &Ctx, a: &Args) -> Result<Value> {
    let mut p = some(a, &["from", "to", "ids", "status", "additionalData", "offset"]);
    let limit = a.int("limit").unwrap_or(20).clamp(1, 1000);
    p.insert("limit".into(), json!(limit));
    let mut out = c.api("orders/get", Value::Object(p)).await?;
    if !out.is_object() {
        out = json!({ "orders": [] });
    }
    if out["orders"].as_array().map_or(0, Vec::len) as i64 == limit {
        out["nextOffset"] = json!(a.int("offset").unwrap_or(0) + limit);
    }
    if let Some(list) = out["orders"].as_array_mut() {
        c.lean(list);
    }
    Ok(out)
}

async fn list_orders(c: &Ctx, a: &Args) -> Result<Value> {
    orders_get(c, &a.obj("filters").unwrap_or_default()).await
}

async fn by_number(c: &Ctx, ids: &[i64]) -> Result<HashMap<i64, Value>> {
    let v = c.api("orders/get", json!({ "ids": ids, "limit": ids.len() })).await?;
    Ok(v["orders"].as_array().into_iter().flatten().filter_map(|o| Some((o["order_id"].as_i64()?, o.clone()))).collect())
}

async fn get_order(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.int("order_id").unwrap_or(0);
    let Some(mut order) = by_number(c, &[id]).await?.remove(&id) else {
        return Err(not_found(format!("There is no order {id}")).hint("order_id is the order number, not the record id of the admin panel"));
    };
    c.lean(std::slice::from_mut(&mut order));
    Ok(order)
}

async fn update_status(c: &Ctx, a: &Args) -> Result<Value> {
    let mut b = Args(some(a, &["returnStock", "dryRun"]));
    b.0.insert("orders".into(), json!([{ "order_id": a.int("order_id"), "status": a.int("status_id") }]));
    orders_update(c, &b).await
}

/// The current value of a field of an order, in the shape of the write.
fn now(order: &Value, field: &str) -> Value {
    match field {
        "status" => order["stat_status"].clone(),
        "tracking_code" => json!(order["tracking_code"].as_str().or_else(|| order["delivery_data"]["tnNumber"].as_str()).unwrap_or("")),
        _ => order[field].clone(),
    }
}

/// Compares the orders of the store with the wanted values.
fn compare(want: &[Value], orders: &HashMap<i64, Value>) -> (Vec<Value>, Vec<i64>) {
    let (mut changes, mut unknown) = (Vec::new(), Vec::new());
    for w in want {
        let id = w["order_id"].as_i64().unwrap_or(0);
        let Some(o) = orders.get(&id) else {
            unknown.push(id);
            continue;
        };
        for (k, to) in w.as_object().into_iter().flatten().filter(|(k, _)| *k != "order_id") {
            let from = now(o, k);
            if from != *to {
                changes.push(json!({ "order_id": id, "field": k, "from": from, "to": to }));
            }
        }
    }
    (changes, unknown)
}

async fn orders_update(c: &Ctx, a: &Args) -> Result<Value> {
    let want = a.list("orders");
    if want.is_empty() || want.iter().any(|o| o.as_object().is_none_or(|m| m.len() < 2)) {
        return Err(bad_args("Each order needs order_id and at least one of status, tracking_code, payed"));
    }
    let ids: Vec<i64> = want.iter().filter_map(|o| o["order_id"].as_i64()).collect();
    let (changes, unknown) = compare(want, &by_number(c, &ids).await?);
    if !unknown.is_empty() {
        return Err(not_found(format!("There are no orders {unknown:?}")).hint("Nothing changed. order_id is the order number"));
    }
    let cancels: Vec<i64> = changes.iter().filter(|x| x["field"] == "status" && x["to"] == CANCELLED).filter_map(|x| x["order_id"].as_i64()).collect();
    if cancels.is_empty() && a.has("returnStock") && !want.iter().any(|o| o["status"] == CANCELLED) {
        return Err(bad_args("returnStock works only with status 4"));
    }
    if a.dry() {
        let mut out = json!({ "dryRun": true, "changes": changes });
        if !cancels.is_empty() {
            out["warning"] = json!(match a.bool("returnStock") {
                Some(true) => "Status 4 is final. The goods go back on stock",
                Some(false) => "Status 4 is final. The goods stay written off, nobody can return them later",
                None => "Status 4 is final. Say returnStock: true puts the goods back on stock, false leaves them written off",
            });
        }
        return Ok(out);
    }
    if changes.is_empty() {
        return Ok(json!({ "saved": true, "changes": [], "note": "The orders already have these values" }));
    }
    if !cancels.is_empty() && !a.has("returnStock") {
        return Err(needs_confirm(format!("Orders {cancels:?} become cancelled. This is final, so say what happens with the goods"))
            .hint("returnStock:true puts them back on stock, false leaves them written off"));
    }

    // The public API cannot return goods to stock. The editor of the panel can.
    let by_panel: &[i64] = if a.flag("returnStock") { &cancels } else { &[] };
    let payload: Vec<Value> = want
        .iter()
        .filter_map(|o| {
            let mut m = o.as_object()?.clone();
            if by_panel.contains(&m["order_id"].as_i64()?) {
                m.remove("status");
            }
            (m.len() > 1).then_some(Value::Object(m))
        })
        .collect();
    let mut log = Value::Null;
    if !payload.is_empty() {
        log = c.api("orders/update", json!({ "orders": payload })).await?;
    }
    let mut stock = Vec::new();
    for id in by_panel {
        stock.push(order_admin::cancel_with_stock(c, *id).await?);
    }
    let (left, _) = compare(want, &by_number(c, &ids).await?);
    let mut out = json!({ "saved": left.is_empty(), "changes": changes });
    if !left.is_empty() {
        out["notSaved"] = json!(left);
        out["storeAnswer"] = log;
    }
    if !stock.is_empty() {
        out["returnedToStock"] = json!(stock);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_has_only_the_fields_that_change() {
        let orders = HashMap::from([(5, json!({"order_id":5,"stat_status":1,"payed":0,"delivery_data":{"tnNumber":null}}))]);
        let want = [json!({"order_id":5,"status":2,"payed":0,"tracking_code":"204"}), json!({"order_id":9,"status":2})];
        let (changes, unknown) = compare(&want, &orders);
        assert_eq!(changes, [json!({"order_id":5,"field":"status","from":1,"to":2}), json!({"order_id":5,"field":"tracking_code","from":"","to":"204"})]);
        assert_eq!(unknown, [9]);
    }
}
