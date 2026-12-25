//! Phones, messengers and e-mails that a buyer sees in the header and on the contacts page.
//!
//! One table of the settings page has the rows of every language. A write replaces
//! the rows of one language and sends the other rows as they are.

use super::settings::PAGE;
use super::{Ctx, Op};
use crate::admin::Form;
use crate::admin::edit::Target;
use crate::error::{Error, Kind, Result, bad_args};
use crate::op;
use crate::schema::{Args, DRY, LANG, Param, T, lang_index, lang_name, opt, req};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const GROUP: &str = "settings";
const TABLE: &str = "extra[contacts_data][common]";
const TYPES: &[&str] = &["phone", "viber", "telegram", "whatsapp", "email", "skype", "raw"];
/// The id of a row that the store does not have yet.
const NEW: &str = "NEW";

const CONTACT: &[Param] = &[
    req("type", T::Enum(TYPES), "raw is a free text"),
    req("value", T::Str, "+380…, a nickname, an address"),
    opt("display", T::Str, "What the site shows, e.g. «067 000 00 00»"),
    opt("icon", T::Enum(&["auto", "ks", "vodafone", "life", "phone"]), "Only for a phone. Default auto"),
];

pub const OPS: &[Op] = &[op!(Write "horoshop_admin_store_contacts", "Phones and messengers of the store",
    "Reads the contacts of the header and of the contacts page. With contacts it replaces all rows of one language, so send the full list. Other languages stay.",
    "телефон магазину телефон магазина контакти контакты viber telegram whatsapp email пошта почта месенджер",
    [opt("contacts", T::List(&T::Obj(CONTACT)), "The full new list. Omit to read"), opt("lang", LANG, "Default: the main one"), DRY], contacts)];

#[derive(Debug, Clone, Default, PartialEq)]
struct Row {
    id: String,
    lang: u8,
    kind: String,
    value: String,
    display: String,
    icon: String,
}

impl Row {
    /// Everything but the id.
    fn same(&self, o: &Row) -> bool {
        (self.lang, &self.kind, &self.value, &self.display) == (o.lang, &o.kind, &o.value, &o.display) && (self.kind != "phone" || self.icon == o.icon)
    }

    fn json(&self) -> Value {
        let mut m = Map::new();
        m.insert("type".into(), json!(self.kind));
        m.insert("value".into(), json!(self.value));
        for (k, v) in [("display", &self.display), ("icon", &self.icon)] {
            if !v.is_empty() && v != "auto" {
                m.insert(k.into(), json!(v));
            }
        }
        m.insert("lang".into(), json!(lang_name(self.lang)));
        Value::Object(m)
    }

    fn fields(&self, index: usize) -> Vec<(String, String)> {
        let name = |k: &str| format!("{TABLE}[{index}][{k}]");
        let mut out = vec![
            (name("id"), self.id.clone()),
            (name("i18n_language"), self.lang.to_string()),
            (name("type"), self.kind.clone()),
            (name("value"), self.value.clone()),
            (name("display_value"), self.display.clone()),
        ];
        // Only a phone has a list of icons.
        if self.kind == "phone" {
            out.push((name("icon"), if self.icon.is_empty() { "auto".into() } else { self.icon.clone() }));
        }
        out.push((name("sort_order"), index.to_string()));
        out
    }
}

/// The rows in the order of the page.
fn rows(f: &Form) -> Vec<Row> {
    let mut by: BTreeMap<usize, Row> = BTreeMap::new();
    for name in f.names() {
        let Some((index, key)) = name.strip_prefix(TABLE).and_then(|r| r.strip_prefix('[')).and_then(|r| r.split_once("][")) else { continue };
        let Ok(index) = index.parse() else { continue };
        let v = f.show(name).unwrap_or_default();
        let row: &mut Row = by.entry(index).or_default();
        match key.trim_end_matches(']') {
            "id" => row.id = v,
            "i18n_language" => row.lang = v.parse().unwrap_or(0),
            "type" => row.kind = v,
            "value" => row.value = v,
            "display_value" => row.display = v,
            "icon" => row.icon = v,
            _ => {}
        }
    }
    by.into_values().collect()
}

fn wanted(a: &Args, lang: u8) -> Result<Vec<Row>> {
    a.list("contacts")
        .iter()
        .map(|v| {
            let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
            let row = Row { id: NEW.into(), lang, kind: text("type"), value: text("value"), display: text("display"), icon: text("icon") };
            if row.value.is_empty() {
                return Err(bad_args(format!("A contact of the type {} has an empty value", row.kind)));
            }
            if row.kind == "email" && !row.value.contains('@') {
                return Err(bad_args(format!("«{}» is not an e-mail address", row.value)));
            }
            if row.kind == "phone" && row.value.chars().filter(char::is_ascii_digit).count() < 3 {
                return Err(bad_args(format!("«{}» is not a phone number", row.value)));
            }
            Ok(row)
        })
        .collect()
}

/// The new table: the rows of this language are replaced, the others stay in their places.
fn merged(now: &[Row], new: Vec<Row>, lang: u8) -> Vec<Row> {
    let mut old_ids = now.iter().filter(|r| r.lang == lang).map(|r| r.id.clone());
    let mut new = new.into_iter().map(|mut r| {
        r.id = old_ids.next().unwrap_or_else(|| NEW.into());
        if r.kind == "phone" && r.icon.is_empty() {
            r.icon = "auto".into();
        }
        r
    });
    let mut out: Vec<Row> = Vec::new();
    for r in now {
        if r.lang == lang { out.extend(new.next()) } else { out.push(r.clone()) }
    }
    out.extend(new);
    out
}

async fn contacts(c: &Ctx, a: &Args) -> Result<Value> {
    let t = Target { url: Some(PAGE.into()), ..Target::default() };
    let (form, langs) = tokio::try_join!(c.admin().form(&t), c.admin().languages())?;
    let mut form = form;
    let now = rows(&form);
    let shown = |l: &[Row]| l.iter().map(Row::json).collect::<Vec<_>>();
    if !a.has("contacts") {
        return Ok(json!({ "contacts": shown(&now) }));
    }
    let main = langs.iter().find(|l| l.main).map_or(3, |l| l.id);
    let lang = a.str("lang").map_or(Ok(main), lang_index)?;
    let table = merged(&now, wanted(a, lang)?, lang);
    let of = |l: &[Row], lang: u8| l.iter().filter(|r| r.lang == lang).cloned().collect::<Vec<_>>();
    let mut out = json!({ "lang": lang_name(lang), "from": shown(&of(&now, lang)), "to": shown(&of(&table, lang)) });
    let others = now.len() - of(&now, lang).len();
    if others > 0 {
        out["otherLanguages"] = json!(format!("{others} rows stay as they are"));
    }
    let equal = |a: &[Row], b: &[Row]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y));
    if equal(&now, &table) {
        out["unchanged"] = json!(true);
        return Ok(out);
    }
    if lang != main && table.iter().any(|r| r.id == NEW) {
        out["warning"] = json!(format!("The store gives a new row to its main language {}, also when it is sent as {}", lang_name(main), lang_name(lang)));
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    form.drop_field(|n| n.starts_with(&format!("{TABLE}[")));
    for (i, r) in table.iter().enumerate() {
        for (name, value) in r.fields(i) {
            form.set(&name, &value.into());
        }
    }
    c.admin().submit(&form, &[]).await?;
    let after = rows(&c.admin().form(&t).await?);
    if !equal(&after, &table) {
        return Err(Error::new(Kind::NotSaved, "The store keeps other contacts than the ones that were sent")
            .details(json!({ "sent": shown(&table), "stored": shown(&after) })));
    }
    out["saved"] = json!(true);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, lang: u8, value: &str) -> Row {
        Row { id: id.into(), lang, kind: "phone".into(), value: value.into(), icon: "auto".into(), ..Row::default() }
    }

    #[test]
    fn one_language_is_replaced_and_the_others_stay() {
        let now = [row("1", 3, "a"), row("2", 1, "b"), row("3", 3, "c")];
        let ids = |l: &[Row]| l.iter().map(|r| format!("{}{}{}", r.id, r.lang, r.value)).collect::<Vec<_>>();
        assert_eq!(ids(&merged(&now, vec![row("NEW", 3, "x")], 3)), ["13x", "21b"]);
        assert_eq!(ids(&merged(&now, vec![row("NEW", 3, "x"), row("NEW", 3, "y"), row("NEW", 3, "z")], 3)), ["13x", "21b", "33y", "NEW3z"]);
        assert_eq!(ids(&merged(&now, vec![], 3)), ["21b"]);
    }

    #[test]
    fn the_table_of_the_page_is_read() {
        let page = r#"<form name="editDoc" action="/x"><input type="hidden" name="extra[contacts_data][common]">
          <input type="hidden" name="extra[contacts_data][common][0][id]" value="1"><input type="hidden" name="extra[contacts_data][common][0][i18n_language]" value="3">
          <select name="extra[contacts_data][common][0][type]"><option value="phone" selected>T</option><option value="email">E</option></select>
          <input name="extra[contacts_data][common][0][value]" value="+380440000000"><input name="extra[contacts_data][common][0][display_value]" value="044">
          <select name="extra[contacts_data][common][0][icon]"><option value="auto" selected>A</option></select></form>"#;
        let r = rows(&Form::parse(page).unwrap());
        assert_eq!(r, [Row { display: "044".into(), ..row("1", 3, "+380440000000") }]);
        assert_eq!(r[0].json(), json!({ "type": "phone", "value": "+380440000000", "display": "044", "lang": "ua" }));
        assert!(r[0].fields(4).contains(&("extra[contacts_data][common][4][sort_order]".into(), "4".into())));
    }

    #[test]
    fn a_wrong_contact_is_refused() {
        let ask = |v: Value| wanted(&Args(json!({ "contacts": [v] }).as_object().unwrap().clone()), 3);
        assert!(ask(json!({ "type": "phone", "value": "+380670000000" })).is_ok());
        assert!(
            ask(json!({ "type": "email", "value": "shop" })).is_err()
                && ask(json!({ "type": "phone", "value": "call" })).is_err()
                && ask(json!({ "type": "raw", "value": " " })).is_err()
        );
    }
}
