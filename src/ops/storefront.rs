//! The cart and the checkout of the storefront.
//!
//! They are opened with the session of the panel, so the cart is the cart of the
//! signed-in panel user. A browser check of the store is never passed by the program.

use super::{Ctx, Op, products};
use crate::error::{Error, Kind, Result, bad_args, not_found, rejected, unexpected};
use crate::html;
use crate::net::Req;
use crate::op;
use crate::schema::{Args, Param, T, opt, req};
use serde_json::{Map, Value, json};

const GROUP: &str = "storefront";

const APPEND: &str = "appendProduct";
const HASH: Param = req("hash", T::Str, "Hash of a line, from horoshop_cart_get");

pub const OPS: &[Op] = &[
    op!(Read "horoshop_cart_get", "The test cart of the storefront",
        "The cart of the signed-in panel user, not of a buyer: lines with hashes, sum, discount and coupon. For checks of prices and promotions.",
        "кошик корзина перевірка ціни проверка цены знижка скидка", [], cart_get),
    op!(Write "horoshop_cart_add", "Add a product to the test cart",
        "Adds to the cart of the signed-in panel user at once. No order is made.",
        "додати в кошик добавить в корзину",
        [req("product", T::Id, "Article, or product id. Only digits: the id"), opt("quantity", T::Int, "Default 1"), opt("type", T::Str, "Default product")], cart_add),
    op!(Write "horoshop_cart_set_quantity", "Quantity of a cart line",
        "Sets the quantity of one line of the test cart at once.", "кількість в кошику количество в корзине", [HASH, req("quantity", T::Int, "1 or more")], cart_set),
    op!(Write "horoshop_cart_remove", "Remove a cart line",
        "Removes one line of the test cart at once.", "видалити з кошика удалить из корзины очистити кошик очистить корзину", [HASH], cart_remove),
    op!(Write "horoshop_cart_apply_coupon", "Try a coupon in the test cart",
        "Applies a coupon code to the test cart at once and says whether it works and why not.", "купон промокод перевірити купон проверить купон",
        [req("code", T::Str, "Coupon or gift card")], cart_coupon),
    op!(Read "horoshop_checkout_inspect", "What the checkout offers",
        "Delivery and payment options and the form fields that a buyer sees for the test cart. An empty cart has no checkout.",
        "оформлення замовлення оформление заказа способи доставки оплати способы", [], checkout),
];

/// The short page that a store gives to a program that it does not know.
fn check_page(text: &str) -> Result<()> {
    if text.len() < 2000 && text.contains("defaultHash") {
        return Err(Error::new(Kind::Rejected, "The store asks for a browser check").hint("Open the store in a browser"));
    }
    Ok(())
}

/// One action of the cart. Only a read can be sent again.
async fn cart(c: &Ctx, action: &str, fields: &[(&str, &str)], read: bool) -> Result<Value> {
    let mut all = vec![("id", "1")];
    all.extend_from_slice(fields);
    let r = c.admin().widget(&format!("/_widget/ajax_cart/{action}/"), &all, read).await?;
    check_page(&r.text)?;
    if !r.ok() {
        return Err(refusal(action, &r.message()));
    }
    Ok(r.response)
}

/// The words of the store. For an unknown product it sends a list with an empty text.
fn refusal(action: &str, message: &str) -> Error {
    let e = match message.trim_matches(['[', ']', '"', ' ']) {
        "" => rejected("The cart refused the change"),
        why => rejected(format!("The cart refused the change: {why}")),
    };
    if action == APPEND { e.hint("The product may not exist, or it cannot be bought") } else { e }
}

/// The answer of the cart without what only the page needs.
fn summary(response: &Value) -> Value {
    let t = &response["total"];
    let pick = |v: &Value, keys: &[&str]| -> Value {
        Value::Object(keys.iter().filter_map(|k| Some((k.to_string(), v.get(*k).filter(|x| !x.is_null())?.clone()))).collect::<Map<_, _>>())
    };
    // An empty cart sends a list, a full one an object by hash.
    let items: Vec<&Value> = match &t["items"] {
        Value::Object(m) => m.values().collect(),
        Value::Array(a) => a.iter().collect(),
        _ => Vec::new(),
    };
    let items: Vec<Value> = items.iter().map(|i| pick(i, &["hash", "id", "type", "article", "title", "quantity", "price", "is_available"])).collect();
    let mut out = json!({ "items": items, "quantity": t["total"]["quantity"], "sum": t["total"]["sum"], "sumWithoutDiscount": t["total"]["default"] });
    if t["discount"]["discount_value"].as_f64().is_some_and(|v| v != 0.0) {
        out["discount"] = pick(&t["discount"], &["discount_percent", "discount_value"]);
    }
    if t["coupon_data"]["code"].as_str().is_some_and(|c| !c.is_empty()) {
        out["coupon"] = pick(&t["coupon_data"], &["code", "sum", "percent", "conformityError"]);
    }
    let errors = &response["errors"];
    if errors.as_array().is_some_and(|a| !a.is_empty()) || errors.as_object().is_some_and(|m| !m.is_empty()) {
        out["errors"] = errors.clone();
    }
    out
}

async fn read_cart(c: &Ctx) -> Result<Value> {
    Ok(summary(&cart(c, "init", &[], true).await?))
}

async fn cart_get(c: &Ctx, _: &Args) -> Result<Value> {
    read_cart(c).await
}

fn line<'a>(cart: &'a Value, key: &str, value: &str) -> Option<&'a Value> {
    cart["items"].as_array()?.iter().find(|i| i[key].as_str().map(String::from).unwrap_or_else(|| i[key].to_string()) == value)
}

/// The cart knows only ids, a person names the article.
async fn product_id(c: &Ctx, product: &str) -> Result<String> {
    if product.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(product.to_string());
    }
    let found = products::find_products(c, &[product.to_string()], &[]).await?;
    found.rows.first().map(|r| r.id.clone()).ok_or_else(|| not_found(format!("There is no product with the article {product}")))
}

async fn cart_add(c: &Ctx, a: &Args) -> Result<Value> {
    let kind = a.str("type").unwrap_or("product");
    let quantity = a.int("quantity").unwrap_or(1);
    if quantity < 1 {
        return Err(bad_args("quantity starts at 1"));
    }
    let quantity = quantity.to_string();
    let product = &product_id(c, a.need("product")?).await?;
    let out = summary(&cart(c, APPEND, &[("product[id]", product), ("product[type]", kind), ("product[quantity]", &quantity)], false).await?);
    if line(&out, "id", product).is_none() {
        return Err(rejected(format!("The cart did not take the product {product}")).hint("The id may not exist, or the product cannot be bought"));
    }
    Ok(out)
}

/// The cart, if it has this line.
async fn cart_with(c: &Ctx, hash: &str) -> Result<()> {
    if line(&read_cart(c).await?, "hash", hash).is_none() {
        return Err(bad_args(format!("The cart has no line {hash}")).hint("horoshop_cart_get shows the hashes"));
    }
    Ok(())
}

async fn cart_set(c: &Ctx, a: &Args) -> Result<Value> {
    let hash = a.need("hash")?;
    let quantity = a.int("quantity").unwrap_or(0);
    if quantity < 1 {
        return Err(bad_args("quantity starts at 1").hint("horoshop_cart_remove removes a line"));
    }
    cart_with(c, hash).await?;
    let out = summary(&cart(c, "setProductQuantityByHash", &[("hash", hash), ("quantity", &quantity.to_string())], false).await?);
    let now = line(&out, "hash", hash).and_then(|i| i["quantity"].as_i64());
    if now != Some(quantity) {
        return Err(rejected(format!("The store kept another quantity: {now:?}")).hint("The product may have a limit or too little stock"));
    }
    Ok(out)
}

async fn cart_remove(c: &Ctx, a: &Args) -> Result<Value> {
    let hash = a.need("hash")?;
    cart_with(c, hash).await?;
    let out = summary(&cart(c, "removeProductByHash", &[("hash", hash)], false).await?);
    if line(&out, "hash", hash).is_some() {
        return Err(rejected("The line stays in the cart"));
    }
    Ok(out)
}

async fn cart_coupon(c: &Ctx, a: &Args) -> Result<Value> {
    let code = a.need("code")?;
    let mut out = summary(&cart(c, "setCouponCode", &[("code", code), ("skin", "")], false).await?);
    let coupon = &out["coupon"];
    let applied = coupon["code"].as_str().is_some_and(|c| c.eq_ignore_ascii_case(code))
        && ["sum", "percent"].iter().any(|k| coupon[*k].as_f64().is_some_and(|v| v != 0.0));
    out["applied"] = json!(applied);
    Ok(out)
}

/// The options of a select of the page: `[{id, title}]`.
fn options(page: &str, name: &str) -> Vec<Value> {
    let Some(select) = html::tags(page).find(|t| t.opens("select") && t.raw_attr("name") == Some(name)) else {
        return Vec::new();
    };
    let inner = html::inner(page, &select);
    html::tags(inner)
        .filter(|t| t.opens("option"))
        .filter_map(|t| Some(json!({ "id": t.attr("value").filter(|v| !v.is_empty())?, "title": html::text(html::inner(inner, &t)) })))
        .collect()
}

/// The names of the fields that a buyer fills in the checkout form.
fn form_fields(page: &str) -> Vec<String> {
    let Some(form) = html::tags(page).find(|t| t.opens("form") && t.raw_attr("id") == Some("checkout-container")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for t in html::tags(html::inner(page, &form)).filter(|t| t.opens("input") || t.opens("select") || t.opens("textarea")) {
        match t.raw_attr("name") {
            Some(n) if t.raw_attr("type") != Some("hidden") && n != "CSRFToken" && !out.iter().any(|o| o == n) => out.push(n.to_string()),
            _ => {}
        }
    }
    out
}

async fn checkout(c: &Ctx, _: &Args) -> Result<Value> {
    let r = c.admin().send(Req::get("/checkout/").follow(false)).await?;
    if (300..400).contains(&r.status) {
        return Ok(json!({ "reachable": false, "note": "The store does not open the checkout. An empty cart has none: add a product first" }));
    }
    if r.status != 200 {
        return Err(unexpected(format!("The checkout page: HTTP {}", r.status)));
    }
    let page = r.text();
    check_page(&page)?;
    let fields = form_fields(&page);
    if fields.is_empty() {
        return Ok(json!({ "reachable": false, "note": "The page has no checkout form. An empty cart has none: add a product first" }));
    }
    Ok(
        json!({ "reachable": true, "delivery": options(&page, "Delivery[delivery_type]"), "payment": options(&page, "Payment[payment_type]"), "fields": fields }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cart_answer_keeps_what_a_person_checks() {
        let v = summary(&json!({"total":{"items":{"h1":{"hash":"h1","id":5,"quantity":2,"price":10,"img":"/x","title":"T"}},
            "discount":{"discount_percent":0,"discount_value":0},"coupon_data":{"code":"","sum":0},"total":{"sum":20,"default":20,"quantity":2}},"errors":[]}));
        assert_eq!(v, json!({"items":[{"hash":"h1","id":5,"title":"T","quantity":2,"price":10}],"quantity":2,"sum":20,"sumWithoutDiscount":20}));
        assert!(line(&v, "id", "5").is_some() && line(&v, "hash", "h1").is_some() && line(&v, "hash", "h2").is_none());
        assert_eq!(summary(&json!({"total":{"items":[]}}))["items"], json!([]));
    }

    #[test]
    fn a_refusal_gives_the_words_of_the_store() {
        let e = refusal("setCouponCode", "Код неправильний");
        assert_eq!((e.message.as_str(), e.hint), ("The cart refused the change: Код неправильний", None));
        let e = refusal(APPEND, "[\"\"]");
        assert_eq!(e.message, "The cart refused the change");
        assert!(e.hint.unwrap().contains("cannot be bought"));
    }

    #[test]
    fn the_checkout_gives_options_and_fields() {
        let page = r#"<form id="checkout-container"><input type="hidden" name="back"><input name="Recipient[delivery_name]" type="text">
            <select name="Delivery[delivery_type]"><option value="8"> Pickup </option><option value="">—</option></select></form>"#;
        assert_eq!(options(page, "Delivery[delivery_type]"), [json!({"id":"8","title":"Pickup"})]);
        assert_eq!(form_fields(page), ["Recipient[delivery_name]", "Delivery[delivery_type]"]);
        assert!(check_page("<script>var defaultHash = \"x\";</script>").is_err() && check_page("<html></html>").is_ok());
    }
}
