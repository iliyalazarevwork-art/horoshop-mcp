//! One way to pay or one way to deliver.

use super::{Ctx, Op};
use crate::admin::{Edit, kinds};
use crate::error::{Result, bad_args};
use crate::op;
use crate::schema::{Args, DRY, Param, T, lang_index, opt, req};
use serde_json::{Value, json};

const GROUP: &str = "checkout";
const TITLES: &[Param] = &[opt("ua", T::Str, ""), opt("ru", T::Str, ""), opt("en", T::Str, ""), opt("pl", T::Str, ""), opt("ro", T::Str, "")];

pub const OPS: &[Op] = &[op!(Write "horoshop_admin_checkout_option_set", "Turn a payment or a delivery on or off",
    "Shows or hides one way to pay or to deliver at the checkout, and changes its name. The ids: horoshop_payment_export and horoshop_delivery_export. A new one: horoshop_admin_record_save with the entity payment_methods or delivery_methods and the id addnew.",
    "спосіб оплати способ оплаты доставка доставки увімкнути включить вимкнути отключить нова пошта самовивіз готівка",
    [
        req("kind", T::Enum(&["payment", "delivery"]), "What the id is"), req("id", T::Id, "From the export of the same kind"), opt("enabled", T::Bool, "Buyers see it"),
        opt("titles", T::Obj(TITLES), "Name by language"), DRY,
    ], set)];

fn edit(a: &Args, form: &str) -> Result<Edit> {
    let mut e = Edit::default();
    if let Some(v) = a.bool("enabled") {
        e.named("enabled", format!("{form}[enabled]"), v);
    }
    for (lang, title) in a.obj("titles").unwrap_or_default().0 {
        let title = title.as_str().unwrap_or("").trim().to_string();
        if title.is_empty() {
            return Err(bad_args(format!("The name in {lang} is empty")));
        }
        e.named(format!("title.{lang}"), format!("{form}[i18n][{}][title]", lang_index(&lang)?), title);
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change: give enabled or titles"));
    }
    Ok(e)
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    let (slug, form) = if a.need("kind")? == "payment" { ("payment_methods", "payment_type") } else { ("delivery_methods", "delivery") };
    let e = edit(a, form)?;
    let titles = a.obj("titles").unwrap_or_default().0;
    let langs: Vec<&str> = titles.keys().map(String::as_str).collect();
    if let Some(lost) = c.admin().lost_languages(&langs).await? {
        return Err(bad_args(lost));
    }
    let id = a.need("id")?;
    let t = c.admin().target(kinds::find(slug)?, id, None).await?;
    let mut out = c.admin().edit(&t, &e, a.dry()).await?;
    out["kind"] = json!(a.need("kind")?);
    out["id"] = json!(id);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_have_the_name_of_their_form() {
        let a = Args(json!({ "enabled": false, "titles": { "ua": "Нова пошта", "ru": "Новая почта" } }).as_object().unwrap().clone());
        let e = edit(&a, "delivery").unwrap();
        assert_eq!(e.set.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["delivery[enabled]", "delivery[i18n][3][title]", "delivery[i18n][1][title]"]);
        assert!(edit(&Args::default(), "delivery").is_err());
        assert!(edit(&Args(json!({ "titles": { "ua": " " } }).as_object().unwrap().clone()), "delivery").is_err());
    }
}
