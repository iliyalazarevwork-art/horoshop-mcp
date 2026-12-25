//! Coupons and gift certificates in bulk.

use super::{Ctx, Op};
use crate::admin::kinds;
use crate::admin::list::{Filter, Query, Test};
use crate::admin::session::CHECKCODE;
use crate::error::{Error, Kind, Result, bad_args};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use crate::time::{is_day, today};
use serde_json::{Value, json};
use std::collections::HashSet;

const GROUP: &str = "customers";
/// The limit of the store for one call.
const MOST: i64 = 500_000;
const CODES: usize = 200;
/// The uses of a coupon when nobody says it, as the panel does.
const USES: i64 = 100;

pub const OPS: &[Op] = &[op!(Write "horoshop_admin_coupons_generate", "Make coupons or certificates",
    "Makes discount codes in bulk. certificate: a sum of money for one use. coupon: a percent for several uses. The store invents the codes, the answer gives them. The list: horoshop_admin_list entity=coupons.",
    "купон промокод сертифікат сертификат згенерувати сгенерировать знижка скидка",
    [
        req("kind", T::Enum(&["certificate", "coupon"]), "certificate takes money off, coupon takes a percent off"), req("amount", T::Num, "Certificate: money. Coupon: percent"),
        req("count", T::Int, "How many codes, up to 500000"), req("validUntil", T::Str, "Last day, YYYY-MM-DD"),
        opt("usesPerCoupon", T::Int, "Only for coupon. Default 100"), DRY,
    ], generate)];

struct Order {
    certificate: bool,
    amount: f64,
    count: i64,
    until: String,
    uses: i64,
}

fn order(a: &Args) -> Result<Order> {
    let certificate = a.need("kind")? == "certificate";
    let amount = a.num("amount").filter(|n| *n > 0.0).ok_or_else(|| bad_args("amount must be more than 0"))?;
    if !certificate && amount > 100.0 {
        return Err(bad_args("A coupon is a percent, so amount goes up to 100").hint("For a sum of money use kind certificate"));
    }
    let count = a.int("count").unwrap_or(0);
    if !(1..=MOST).contains(&count) {
        return Err(bad_args(format!("count goes from 1 to {MOST}")));
    }
    let until = a.need("validUntil")?;
    if !is_day(until) {
        return Err(bad_args(format!("«{until}» is not a date YYYY-MM-DD")));
    }
    if until < today().as_str() {
        return Err(bad_args(format!("The day {until} is in the past, nobody could use the codes")));
    }
    if certificate && a.has("usesPerCoupon") {
        return Err(bad_args("A certificate works one time. usesPerCoupon is only for kind coupon"));
    }
    let uses = a.int("usesPerCoupon").unwrap_or(USES);
    if uses < 1 {
        return Err(bad_args("usesPerCoupon starts at 1"));
    }
    Ok(Order { certificate, amount, count, until: until.into(), uses })
}

/// `50.0` → `50`.
fn plain(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.0}") } else { n.to_string() }
}

/// The same for an answer: a whole amount has no `.0`.
fn number(n: f64) -> Value {
    if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
}

/// The codes with this value and this last day.
fn alike(o: &Order) -> Result<Query> {
    let n = plain(o.amount);
    let mut q = Query::all(kinds::find("coupons")?.handler);
    q.filters = vec![
        Filter { column: "number:0".into(), test: Test::Range(n.clone(), n) },
        Filter { column: "date:0".into(), test: Test::Range(o.until.clone(), o.until.clone()) },
    ];
    Ok(q)
}

async fn generate(c: &Ctx, a: &Args) -> Result<Value> {
    let o = order(a)?;
    let mut out = json!({ "kind": a.need("kind")?, "amount": number(o.amount), "unit": if o.certificate { "money" } else { "percent" }, "count": o.count, "validUntil": o.until });
    if !o.certificate {
        out["usesPerCoupon"] = json!(o.uses);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    let q = alike(&o)?;
    let before: HashSet<String> = c.admin().list(&q).await?.rows.into_iter().map(|r| r.id).collect();
    let (amount, count, uses) = (plain(o.amount), o.count.to_string(), o.uses.to_string());
    let mut fields = vec![
        ("load", "generate_coupons"),
        ("type", if o.certificate { "1" } else { "2" }),
        ("amount", &amount),
        ("count", &count),
        ("date_to", &o.until),
        ("checkcode", CHECKCODE),
    ];
    if !o.certificate {
        fields.push(("quantity", &uses));
    }
    c.admin().post_form("/adminLegacy/js/projectAjax.php", &fields).await?.done("The store did not make the codes")?;
    let after = c.admin().list(&q).await?;
    let code = after.columns.iter().find(|c| c.kind == "input").and_then(|c| after.headers.iter().position(|h| *h == c.label));
    let new: Vec<_> = after.rows.iter().filter(|r| !before.contains(&r.id)).collect();
    if (new.len() as i64) < o.count {
        return Err(Error::new(Kind::NotSaved, format!("The store answered OK, but the list has {} new codes of {}", new.len(), o.count))
            .hint("horoshop_admin_list entity=coupons shows what is there"));
    }
    out["created"] = json!(new.len());
    out["codes"] = json!(new.iter().take(CODES).map(|r| json!({ "id": r.id, "code": code.and_then(|i| r.cells.get(i)) })).collect::<Vec<_>>());
    if new.len() > CODES {
        out["note"] = json!(format!("The first {CODES} codes are here. The rest: horoshop_admin_list entity=coupons"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn an_order_with_no_sense_is_refused() {
        let ok = json!({ "kind": "coupon", "amount": 10, "count": 2, "validUntil": "2099-01-01" });
        let o = order(&args(ok.clone())).unwrap();
        assert_eq!((o.uses, plain(o.amount).as_str(), plain(12.5).as_str()), (USES, "10", "12.5"));
        for (key, bad) in [
            ("amount", json!(0)),
            ("amount", json!(120)),
            ("count", json!(0)),
            ("count", json!(600_000)),
            ("validUntil", json!("2020-01-01")),
            ("validUntil", json!("01.01.2099")),
            ("usesPerCoupon", json!(0)),
        ] {
            let mut v = ok.clone();
            v[key] = bad.clone();
            assert!(order(&args(v)).is_err(), "{key} {bad}");
        }
        assert!(order(&args(json!({ "kind": "certificate", "amount": 500, "count": 1, "validUntil": "2099-01-01", "usesPerCoupon": 2 }))).is_err());
    }
}
