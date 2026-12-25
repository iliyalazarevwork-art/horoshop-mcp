//! The languages of a store and the texts of its interface.

use super::{Ctx, Op};
use crate::admin::Form;
use crate::admin::edit::{Edit, Target, plan, report};
use crate::admin::lang::{self, Lang};
use crate::admin::list::{Filter, Query, Test};
use crate::error::{Result, bad_args, not_found, rejected, unexpected};
use crate::op;
use crate::schema::{Args, DRY, LANG, T, lang_index, opt, req};
use serde_json::{Value, json};
use std::collections::HashSet;

const GROUP: &str = "languages";
const LANGUAGES: u32 = 339;
const L10N: u32 = 340;
const ROWS: i64 = 100;

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_languages", "Store languages", "The languages with their ids, which are on the site, in the panel, and the main one.",
        "мови языки локалізація", [], list),
    op!(Write "horoshop_admin_language_set", "Change a language",
        "Turns a language on or off and sets its name, currency and noindex. The main language stays on. This changes the whole storefront.",
        "увімкнути мову включить язык вимкнути польську валюта",
        [
            req("id", T::Id, "Language id or code"), opt("site_title", T::Str, "Name on the site"), opt("enabled", T::IntEnum(&[0, 1]), "On the site"),
            opt("is_displayed_in_admin", T::IntEnum(&[0, 1]), "Fields in the panel"), opt("currency", T::Str, "Currency id or code, e.g. PLN"),
            opt("noindex", T::IntEnum(&[0, 1]), "Hide from search engines"), DRY,
        ], set),
    op!(Read "horoshop_admin_interface_translation_get", "Find interface texts",
        "Theme texts of the storefront (buttons, labels, headings of characteristics). The key is the source text, often Russian. The value is what a buyer sees.",
        "переклад інтерфейсу перевод интерфейса текст кнопки напис",
        [
            req("search", T::Str, "A part of the text"), opt("searchIn", T::Enum(&["key", "value"]), "Default: both"),
            opt("lang", LANG, "Only this language"), opt("maxRows", T::Int, "Default 100"),
        ], translation_get),
    op!(Write "horoshop_admin_interface_translation_set", "Change an interface text",
        "Sets one theme text, by `id` or by exact `key` with `lang`. Keep the words like {PRICE}.",
        "змінити переклад изменить перевод напис на сайті",
        [
            opt("id", T::Id, "Row id from horoshop_admin_interface_translation_get"), opt("key", T::Str, "Exact key, with lang"),
            opt("lang", LANG, "Language of the row"), req("value", T::Str, "New text"),
            opt("allowPlaceholderLoss", T::Bool, "Allow a text without the words {PRICE}"), DRY,
        ], translation_set),
];

async fn list(c: &Ctx, _: &Args) -> Result<Value> {
    c.admin().forget_languages();
    let l = c.admin().languages().await?;
    Ok(json!({ "languages": l.iter().map(lang::to_json).collect::<Vec<_>>() }))
}

fn find<'a>(langs: &'a [Lang], id: &str) -> Result<&'a Lang> {
    let code = if id.eq_ignore_ascii_case("uk") { "ua" } else { id };
    langs
        .iter()
        .find(|l| l.id.to_string() == id || l.code.eq_ignore_ascii_case(code))
        .ok_or_else(|| not_found(format!("The store has no language «{id}»")).hint("horoshop_admin_languages"))
}

/// `PLN` or `4` → the value of the option.
fn currency_of(form: &Form, wanted: &str) -> Result<String> {
    let options = form.select_of("currency").map(|s| s.options.as_slice()).unwrap_or_default();
    let found = options.iter().find(|o| o.value == wanted || o.label.eq_ignore_ascii_case(wanted)).filter(|o| o.value != "0");
    found.map(|o| o.value.clone()).ok_or_else(|| {
        let list: Vec<String> = options.iter().filter(|o| o.value != "0").map(|o| format!("{} ({})", o.label, o.value)).collect();
        bad_args(format!("There is no currency «{wanted}»")).hint(format!("Currencies: {}", list.join(", ")))
    })
}

fn edit_of(a: &Args, lang: &Lang, form: &Form) -> Result<Edit> {
    let mut e = Edit::default();
    for field in ["enabled", "is_displayed_in_admin", "noindex"] {
        let Some(n) = a.int(field) else { continue };
        if lang.main && field != "noindex" && n == 0 {
            return Err(rejected(format!("«{}» is the main language, it stays on the site and in the panel", lang.code)));
        }
        e.named(field, field, n.to_string());
    }
    if let Some(t) = a.str("site_title") {
        if t.trim().is_empty() {
            return Err(bad_args("site_title is empty"));
        }
        e.named("site_title", "site_title", t);
    }
    if let Some(c) = a.str("currency") {
        e.named("currency", "currency", currency_of(form, c)?);
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change"));
    }
    Ok(e)
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    c.admin().forget_languages();
    let langs = c.admin().languages().await?;
    let lang = find(&langs, a.need("id")?)?;
    let target = Target::new(lang.id.to_string(), LANGUAGES, "h_languages");
    let mut form = c.admin().form(&target).await?;
    let e = edit_of(a, lang, &form)?;
    let p = plan(&mut form, &e)?;
    if a.dry() || p.is_empty() {
        let mut out = p.preview(&e);
        out["dryRun"] = json!(a.dry());
        out["language"] = json!(lang.code);
        return Ok(out);
    }
    let r = c.admin().post_form(form.save_path(), &form.pairs()).await;
    c.admin().forget_languages();
    let r = r?;
    if r.http >= 400 || r.status == "ERROR" {
        return Err(rejected(format!("The language was not saved: {}", r.message())));
    }
    let mut out = report(&p, &e, &c.admin().form(&target).await?)?;
    out["language"] = json!(lang.code);
    Ok(out)
}

struct Text {
    id: String,
    key: String,
    lang: String,
    value: String,
}

/// The columns of the table with a text field: the source text and the shown text.
const KEY: &str = "input:0";
const VALUE: &str = "input:1";

/// Rows of the table with a part of the key or of the value. The store filters them.
async fn find_texts(c: &Ctx, column: &str, text: &str, lang: Option<&str>, limit: usize) -> Result<(Vec<Text>, usize)> {
    let mut q = Query::all(L10N).text(column, text).first(limit);
    if let Some(l) = lang {
        // The options of the column are the language codes or their numbers.
        q.filters.push(Filter { column: "select:0".into(), test: Test::Options(vec![lang_index(l)?.to_string()]) });
    }
    let found = c.admin().list(&q).await?;
    // Where the key, the language and the value sit in a row, by the titles of their columns.
    let at = |kind: &str, n: usize| {
        let title = found.columns.iter().filter(|x| x.kind == kind).nth(n).map(|x| x.label.as_str());
        found.headers.iter().position(|h| Some(h.as_str()) == title).ok_or_else(|| unexpected("The table of interface texts has other columns"))
    };
    let (key, language, value) = (at("input", 0)?, at("select", 0)?, at("input", 1)?);
    let cell = |cells: &[String], i: usize| cells.get(i).cloned().unwrap_or_default();
    let rows =
        found.rows.iter().map(|r| Text { id: r.id.clone(), key: cell(&r.cells, key), lang: cell(&r.cells, language), value: cell(&r.cells, value) }).collect();
    Ok((rows, found.total))
}

/// The rows of both searches. A row with the text in its key and in its value counts once.
fn either(keys: (Vec<Text>, usize), values: (Vec<Text>, usize), limit: usize) -> (Vec<Text>, usize) {
    let (mut rows, total) = (keys.0, keys.1 + values.1);
    let known: HashSet<String> = rows.iter().map(|r| r.id.clone()).collect();
    let (twice, new): (Vec<Text>, Vec<Text>) = values.0.into_iter().partition(|r| known.contains(&r.id));
    rows.extend(new);
    rows.truncate(limit);
    (rows, total - twice.len())
}

async fn translation_get(c: &Ctx, a: &Args) -> Result<Value> {
    let text = a.need("search")?.trim();
    if text.is_empty() {
        return Err(bad_args("search is empty: the table is too big to list"));
    }
    let limit = a.int("maxRows").unwrap_or(ROWS).max(1) as usize;
    let by = |column| find_texts(c, column, text, a.str("lang"), limit);
    let (rows, total) = match a.str("searchIn") {
        Some("key") => by(KEY).await?,
        Some(_) => by(VALUE).await?,
        None => {
            let (keys, values) = tokio::try_join!(by(KEY), by(VALUE))?;
            either(keys, values, limit)
        }
    };
    let rows: Vec<Value> = rows.iter().map(|r| json!({ "id": r.id, "key": r.key, "lang": r.lang, "value": r.value })).collect();
    Ok(json!({ "total": total, "rows": rows }))
}

/// The list shows text without line breaks and double spaces.
fn same_key(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

async fn row_of(c: &Ctx, a: &Args) -> Result<String> {
    if let Some(id) = a.str("id") {
        return Ok(id.to_string());
    }
    let (Some(key), Some(lang)) = (a.str("key"), a.str("lang")) else { return Err(bad_args("Pass `id`, or `key` with `lang`")) };
    let (rows, _) = find_texts(c, KEY, key.trim(), Some(lang), 160).await?;
    let exact: Vec<&Text> = rows.iter().filter(|r| same_key(&r.key, key)).collect();
    match exact.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => {
            let near: Vec<&str> = rows.iter().take(8).map(|r| r.key.as_str()).collect();
            Err(not_found(format!("No {lang} text has the key «{key}»")).hint(match near.is_empty() {
                true => "horoshop_admin_interface_translation_get finds a text by its value and gives the id".to_string(),
                false => format!("Keys with this part: {}", near.join(" | ")),
            }))
        }
        many => Err(bad_args(format!("{} rows have this key, pass `id`: {}", many.len(), many.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(", ")))),
    }
}

async fn translation_set(c: &Ctx, a: &Args) -> Result<Value> {
    let value = a.need("value")?;
    let id = row_of(c, a).await?;
    let target = Target::new(id.as_str(), L10N, "l10n");
    let form = c.admin().form(&target).await?;
    if !form.knows("names[key]") {
        return Err(not_found(format!("There is no interface text with the id {id}")));
    }
    let lang = form.label("names[language]").unwrap_or("").to_string();
    if a.str("lang").is_some_and(|l| l != lang) {
        return Err(bad_args(format!("The row {id} is the {lang} text, not {}", a.str("lang").unwrap_or(""))));
    }
    let mut e = Edit { allow_placeholder_loss: a.flag("allowPlaceholderLoss"), ..Edit::default() };
    e.named("value", "names[value]", value);
    let mut out = c.admin().edit(&target, &e, a.dry()).await?;
    out["id"] = json!(id);
    out["lang"] = json!(lang);
    out["key"] = json!(form.get("names[key]"));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str = "<input name='enabled' type='hidden' value='0'><input name='enabled' type='checkbox' value='1' checked>
        <select name='currency'><option value='0'>-</option><option value='1' selected>UAH</option><option value='4'>PLN</option></select>";

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    fn lang(main: bool) -> Lang {
        Lang { id: 3, code: "ua", enabled: true, editable: true, main }
    }

    #[test]
    fn a_text_found_by_its_key_and_its_value_counts_once() {
        let t = |id: &str| Text { id: id.into(), key: String::new(), lang: "ua".into(), value: String::new() };
        let ids = |r: &[Text]| r.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        let (rows, total) = either((vec![t("1"), t("2")], 2), (vec![t("2"), t("3")], 9), 10);
        assert_eq!((ids(&rows), total), (vec!["1".into(), "2".into(), "3".into()], 10));
        assert_eq!(ids(&either((vec![t("1")], 1), (vec![t("2")], 1), 1).0), ["1"]);
    }

    #[test]
    fn the_main_language_stays_on() {
        let f = Form::fragment(FORM);
        assert!(edit_of(&args(json!({ "enabled": 0 })), &lang(true), &f).is_err());
        let e = edit_of(&args(json!({ "enabled": 0, "currency": "pln" })), &lang(false), &f).unwrap();
        assert_eq!(e.set.len(), 2);
        assert_eq!(currency_of(&f, "4").unwrap(), "4");
        assert!(currency_of(&f, "0").is_err() && currency_of(&f, "GBP").is_err());
    }

    #[test]
    fn a_language_is_found_by_id_or_code() {
        let l = [lang(true)];
        for id in ["3", "ua", "uk", "UA"] {
            assert_eq!(find(&l, id).unwrap().id, 3, "{id}");
        }
        assert!(find(&l, "de").is_err());
        assert!(same_key("Ви  економите\n{PRICE}", "Ви економите {PRICE}"));
    }
}
