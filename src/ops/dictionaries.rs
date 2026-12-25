//! Dictionaries of the product fields and their values.

use super::{Ctx, Op};
use crate::admin::books::{Book, BookValue};
use crate::error::{Result, bad_args, needs_confirm, not_found, rejected};
use crate::op;
use crate::schema::{Args, DRY, LANGS, T, lang_index, lang_name, opt, req, text_of};
use serde_json::{Map, Value, json};

const GROUP: &str = "dictionaries";
const NEW_VALUE: &str = "addnew";
const BOOK: &str = "Dictionary id";
const ALIAS: &str = "The same as book";
const VALUE: &str = "Value id from horoshop_admin_dictionary_values";
const TITLES: T = T::Obj(&[opt("ru", T::Str, ""), opt("ua", T::Str, ""), opt("en", T::Str, ""), opt("pl", T::Str, ""), opt("ro", T::Str, "")]);

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_dictionaries", "List dictionaries", "The dictionaries: lists of values behind select fields of products. `key` is what a template field uses.",
        "довідники справочники списки значень значений матеріал розмір колір", [], list),
    op!(Write "horoshop_admin_dictionary_create", "Create a dictionary", "A new empty dictionary. Add values with horoshop_admin_dictionary_add_value and `book`.",
        "створити довідник создать справочник", [req("title", T::Str, "Name"), DRY], create),
    op!(Write "horoshop_admin_dictionary_rename", "Rename a dictionary", "Changes the name of a dictionary. Values keep their titles.",
        "перейменувати довідник переименовать справочник",
        [opt("book", T::Id, BOOK), opt("id", T::Id, ALIAS), req("title", T::Str, "New name"), DRY], rename),
    op!(Destructive "horoshop_admin_dictionary_delete", "Delete a dictionary",
        "Deletes a dictionary with all its values, forever. Needs confirm:true. Refused when products use a value.",
        "видалити довідник удалить справочник",
        [opt("book", T::Id, BOOK), opt("id", T::Id, ALIAS), opt("confirm", T::Bool, "Must be true to delete"), DRY], delete),
    op!(Read "horoshop_admin_dictionary_values", "Values of a dictionary", "Value ids and titles in the main language. deletable:false means products use the value.",
        "значення довідника значения справочника", [opt("book", T::Id, BOOK), opt("id", T::Id, ALIAS)], values),
    op!(Write "horoshop_admin_dictionary_value_set", "Rename or translate a value",
        "Sets the title of a dictionary value per language. Other languages stay. dryRun shows the current titles.",
        "перекласти значення перевести значение переклад довідника",
        [opt("book", T::Id, BOOK), opt("id", T::Id, ALIAS), req("valueId", T::Id, VALUE), req("titles", TITLES, "New titles by language"), DRY], value_set),
    op!(Write "horoshop_admin_dictionary_add_value", "Add a dictionary value",
        "With `book`: adds the value to the dictionary. Or with `characteristic` + `article`: writes it to this product, which creates the value; then it is in use.",
        "додати значення добавить значение довідник справочник характеристика",
        [
            req("value", T::Str, "Text of the value"), opt("book", T::Id, "Dictionary id, to add without a product"),
            opt("characteristic", T::Str, "Field name of the product, as in the catalog export"), opt("article", T::Str, "Article of the product"), DRY,
        ], add_value),
    op!(Destructive "horoshop_admin_dictionary_value_delete", "Delete a dictionary value", "Deletes one value forever. A value that products use stays: the store does not allow it.",
        "видалити значення удалить значение довідник",
        [opt("book", T::Id, BOOK), opt("id", T::Id, ALIAS), req("valueId", T::Id, VALUE), DRY], value_delete),
];

fn book_id(a: &Args) -> Result<&str> {
    a.str("book").or_else(|| a.str("id")).ok_or_else(|| bad_args("Pass the dictionary id as `book`").hint("horoshop_admin_dictionaries"))
}

fn to_json(b: &Book) -> Value {
    let mut v = json!({ "id": b.id, "name": b.name, "key": b.table });
    if b.system() {
        v["system"] = json!(true);
    }
    v
}

fn value_json(v: &BookValue) -> Value {
    json!({ "id": v.id, "value": v.title, "deletable": v.deletable })
}

async fn list(c: &Ctx, _: &Args) -> Result<Value> {
    let books = c.admin().books().await?;
    Ok(json!({ "total": books.len(), "dictionaries": books.iter().map(to_json).collect::<Vec<_>>() }))
}

/// A name that another dictionary has.
fn taken<'a>(books: &'a [Book], name: &str, own: Option<&str>) -> Option<&'a Book> {
    let n = name.trim().to_lowercase();
    books.iter().find(|b| b.name.to_lowercase() == n && Some(b.id.as_str()) != own)
}

fn name_of(a: &Args) -> Result<&str> {
    let t = a.need("title")?.trim();
    if t.is_empty() { Err(bad_args("The name is empty")) } else { Ok(t) }
}

async fn create(c: &Ctx, a: &Args) -> Result<Value> {
    let title = name_of(a)?;
    let books = c.admin().books().await?;
    if let Some(b) = taken(&books, title, None) {
        return Err(rejected(format!("The dictionary «{}» exists already, id {}", b.name, b.id)));
    }
    if a.dry() {
        return Ok(json!({ "dryRun": true, "willCreate": title }));
    }
    let r = c.admin().widget("/book/createBook", &[("title", title)], false).await?.done("The dictionary was not created")?;
    let id = text_of(&r.response["bookId"]);
    let made = c.admin().books().await?.into_iter().find(|b| b.id == id);
    match made {
        Some(b) => Ok(json!({ "saved": true, "id": b.id, "name": b.name, "key": b.table })),
        None => Err(rejected("The store said OK, but the list has no new dictionary")),
    }
}

fn find<'a>(books: &'a [Book], id: &str) -> Result<&'a Book> {
    books.iter().find(|b| b.id == id).ok_or_else(|| not_found(format!("There is no dictionary {id}")).hint("horoshop_admin_dictionaries shows the ids"))
}

async fn rename(c: &Ctx, a: &Args) -> Result<Value> {
    let (id, title) = (book_id(a)?, name_of(a)?);
    let books = c.admin().books().await?;
    let book = find(&books, id)?;
    if let Some(b) = taken(&books, title, Some(id)) {
        return Err(rejected(format!("The dictionary «{}» exists already, id {}", b.name, b.id)));
    }
    let plan = json!([{ "field": "name", "from": book.name, "to": title }]);
    if a.dry() || book.name == title {
        return Ok(json!({ "dryRun": a.dry(), "book": id, "changes": if book.name == title { json!([]) } else { plan } }));
    }
    c.admin().book_rename(id, title).await?;
    let now = find(&c.admin().books().await?, id)?.name.clone();
    if now != title {
        return Err(rejected(format!("The name did not change, it is still «{now}»")));
    }
    Ok(json!({ "saved": true, "book": id, "changes": plan }))
}

/// Template fields that take their values from this dictionary, as «template: field».
async fn used_by(c: &Ctx, name: &str) -> Result<Vec<String>> {
    let templates = c.admin().templates().await?;
    let groups = futures_util::future::join_all(templates.iter().map(|t| c.admin().template(&t.id))).await;
    let mut out = Vec::new();
    for (t, g) in templates.iter().zip(groups) {
        for f in g?.iter().flat_map(|g| &g.fields).filter(|f| f.book.as_deref() == Some(name)) {
            out.push(format!("{} (template {}): field «{}», param {}", t.name, t.id, f.title, f.id));
        }
    }
    Ok(out)
}

async fn delete(c: &Ctx, a: &Args) -> Result<Value> {
    let id = book_id(a)?;
    let books = c.admin().books().await?;
    let Some(book) = books.iter().find(|b| b.id == id) else {
        return Ok(json!({ "dryRun": a.dry(), "book": id, "deleted": false, "alreadyGone": true }));
    };
    if book.system() {
        return Err(rejected(format!("«{}» is a dictionary of the platform, it stays", book.name)));
    }
    let (values, fields) = tokio::join!(c.admin().book_values(id), used_by(c, &book.name));
    let (values, fields) = (values?, fields?);
    let busy: Vec<&str> = values.iter().filter(|v| !v.deletable).map(|v| v.title.as_str()).collect();
    let in_use = format!("Products use {} values of «{}»: {}. It cannot be deleted until no product has them", busy.len(), book.name, busy.join(", "));
    let mut out = json!({ "dryRun": a.dry(), "book": id, "name": book.name, "values": values.len() });
    if !fields.is_empty() {
        out["usedByFields"] = json!(fields);
    }
    if a.dry() {
        out["canDelete"] = json!(busy.is_empty());
        if !busy.is_empty() {
            out["why"] = json!(in_use);
        }
        return Ok(out);
    }
    if !busy.is_empty() {
        return Err(rejected(in_use));
    }
    if !a.flag("confirm") {
        return Err(needs_confirm(format!("«{}» and its {} values go away forever", book.name, values.len())).hint("Pass confirm:true"));
    }
    c.admin().book_delete(id).await?;
    if c.admin().books().await?.iter().any(|b| b.id == id) {
        return Err(rejected(format!("The store kept the dictionary «{}»", book.name)).hint("A template field or a product still uses it"));
    }
    out["deleted"] = json!(true);
    Ok(out)
}

async fn values(c: &Ctx, a: &Args) -> Result<Value> {
    let id = book_id(a)?;
    let values = c.admin().book_values(id).await?;
    Ok(json!({ "book": id, "total": values.len(), "values": values.iter().map(value_json).collect::<Vec<_>>() }))
}

/// The titles of the editor, by the number of the language.
fn titles_of(form: &crate::admin::Form) -> Vec<(u8, String)> {
    LANGS.iter().filter_map(|(_, i)| Some((*i, form.get(&format!("names[title][{i}]"))?.to_string()))).collect()
}

/// Puts the wanted texts over the current ones. Gives all titles and the changes.
fn merge(now: &[(u8, String)], wanted: &Map<String, Value>) -> Result<(Vec<(u8, String)>, Vec<Value>)> {
    let (mut all, mut changes) = (now.to_vec(), Vec::new());
    for (code, v) in wanted {
        let index = lang_index(code)?;
        let to = text_of(v);
        let Some(slot) = all.iter_mut().find(|(i, _)| *i == index) else {
            return Err(bad_args(format!("The editor of this store has no language «{code}»")));
        };
        if slot.1 != to {
            changes.push(json!({ "field": lang_name(index), "from": slot.1, "to": to }));
            slot.1 = to;
        }
    }
    Ok((all, changes))
}

fn by_lang(titles: &[(u8, String)]) -> Value {
    Value::Object(titles.iter().map(|(i, t)| (lang_name(*i).to_string(), json!(t))).collect())
}

async fn value_set(c: &Ctx, a: &Args) -> Result<Value> {
    let (book, value) = (book_id(a)?, a.need("valueId")?);
    let wanted = a.map("titles").filter(|m| !m.is_empty()).ok_or_else(|| bad_args("titles is empty"))?;
    let now = titles_of(&c.admin().book_value_form(book, value).await?);
    let (all, changes) = merge(&now, wanted)?;
    let mut out = json!({ "dryRun": a.dry(), "book": book, "valueId": value, "current": by_lang(&now), "changes": changes });
    if changes.is_empty() {
        return Ok(out);
    }
    if let Some(twin) = twin(c, book, value, wanted).await? {
        return Err(rejected(format!("Value {} of this dictionary has this title already", twin.id)));
    }
    c.admin().book_value_save(book, value, &all, a.dry()).await?;
    if a.dry() {
        return Ok(out);
    }
    let after = titles_of(&c.admin().book_value_form(book, value).await?);
    let lost: Vec<&str> = all.iter().filter(|t| !after.contains(t)).map(|(i, _)| lang_name(*i)).collect();
    if !lost.is_empty() {
        return Err(crate::error::Error::new(crate::error::Kind::NotSaved, format!("The store did not keep the titles of: {}", lost.join(", "))));
    }
    out["saved"] = json!(true);
    out["current"] = by_lang(&after);
    Ok(out)
}

/// Another value with the new title of the main language. The store takes such a double on a change.
async fn twin(c: &Ctx, book: &str, value: &str, wanted: &Map<String, Value>) -> Result<Option<BookValue>> {
    let main = c.admin().languages().await?.into_iter().find(|l| l.main).map_or("ua", |l| l.code);
    let Some(title) = wanted.get(main).map(text_of) else { return Ok(None) };
    Ok(c.admin().book_values(book).await?.into_iter().find(|v| v.id != value && v.title == title.trim()))
}

async fn add_value(c: &Ctx, a: &Args) -> Result<Value> {
    let value = a.need("value")?.trim();
    if value.is_empty() {
        return Err(bad_args("The value is empty"));
    }
    match (a.str("book"), a.str("characteristic"), a.str("article")) {
        (Some(book), None, None) => add_to_book(c, a, book, value).await,
        (None, Some(field), Some(article)) => add_by_product(c, a, field, article, value).await,
        _ => Err(bad_args("Pass `book`, or `characteristic` with `article`")),
    }
}

async fn add_to_book(c: &Ctx, a: &Args, book: &str, value: &str) -> Result<Value> {
    let (before, langs) = tokio::join!(c.admin().book_values(book), c.admin().languages());
    let (before, main) = (before?, langs?.into_iter().find(|l| l.main).map_or(3, |l| l.id));
    if let Some(v) = before.iter().find(|v| v.title == value) {
        return Ok(json!({ "dryRun": a.dry(), "book": book, "alreadyThere": true, "valueId": v.id }));
    }
    c.admin().book_value_save(book, NEW_VALUE, &[(main, value.to_string())], a.dry()).await?;
    if a.dry() {
        return Ok(json!({ "dryRun": true, "book": book, "willAdd": value }));
    }
    let made = c.admin().book_values(book).await?.into_iter().find(|v| v.title == value && !before.iter().any(|b| b.id == v.id));
    let Some(v) = made else { return Err(rejected("The store said OK, but the dictionary has no new value")) };
    Ok(json!({ "saved": true, "book": book, "valueId": v.id, "value": v.title }))
}

/// The texts of a field of a product: a text, `{value: {ua}}` or a list of these.
fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::Array(l) => l.iter().flat_map(texts).collect(),
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Object(o) => match o.get("value") {
            Some(x) => texts(x),
            None => o.get("ua").or_else(|| o.values().next()).map(texts).unwrap_or_default(),
        },
        _ => Vec::new(),
    }
}

/// The texts of the field on the product. A field of a variant sits next to `price`.
async fn on_product(c: &Ctx, field: &str, article: &str) -> Result<Vec<String>> {
    let ask = json!({ "expr": { "article": article }, "includedParams": ["article", "characteristics", field] });
    let r = c.api("catalog/export", ask).await?;
    let p = r["products"].get(0).ok_or_else(|| not_found(format!("There is no product with the article {article}")))?;
    Ok(texts(p["characteristics"].get(field).unwrap_or(&p[field])))
}

async fn add_by_product(c: &Ctx, a: &Args, field: &str, article: &str, value: &str) -> Result<Value> {
    let before = on_product(c, field, article).await?;
    let mut out = json!({ "dryRun": a.dry(), "article": article, "changes": [{ "field": field, "from": before.join(", "), "to": value }] });
    if a.dry() {
        return Ok(out);
    }
    let product = json!({ "article": article, "characteristics": { field: value } });
    let r = c.api("catalog/import", json!({ "products": [product] })).await?;
    let now = on_product(c, field, article).await?;
    if !now.iter().any(|t| t.trim() == value) {
        return Err(crate::error::Error::new(crate::error::Kind::NotSaved, format!("The product {article} did not get «{value}» in «{field}»"))
            .hint("The template of its category has no such field. horoshop_admin_template_schema shows the names")
            .details(r["log"].clone()));
    }
    out["saved"] = json!(true);
    Ok(out)
}

async fn value_delete(c: &Ctx, a: &Args) -> Result<Value> {
    let (book, value) = (book_id(a)?, a.need("valueId")?);
    let before = c.admin().book_values(book).await?;
    let Some(v) = before.iter().find(|v| v.id == value) else {
        return Ok(json!({ "dryRun": a.dry(), "book": book, "valueId": value, "deleted": false, "alreadyGone": true }));
    };
    let why = format!("Products use «{}», so the store does not delete it. Change these products first", v.title);
    let mut out = json!({ "dryRun": a.dry(), "book": book, "valueId": value, "value": v.title, "deletable": v.deletable });
    if a.dry() {
        if !v.deletable {
            out["why"] = json!(why);
        }
        return Ok(out);
    }
    if !v.deletable {
        return Err(rejected(why));
    }
    c.admin().book_value_delete(book, value).await?;
    let after = c.admin().book_values(book).await?;
    if after.iter().any(|x| x.id == value) {
        return Err(rejected(format!("The store kept the value «{}»", v.title)));
    }
    out["deleted"] = json!(true);
    out["remaining"] = json!(after.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translation_changes_only_what_was_asked() {
        let now = vec![(3, "Євро".to_string()), (1, "Евро".to_string())];
        let want = json!({ "ru": "Европейский", "ua": "Євро" });
        let (all, changes) = merge(&now, want.as_object().unwrap()).unwrap();
        assert_eq!(all, [(3, "Євро".to_string()), (1, "Европейский".to_string())]);
        assert_eq!(changes, [json!({ "field": "ru", "from": "Евро", "to": "Европейский" })]);
        assert!(merge(&now, json!({ "pl": "x" }).as_object().unwrap()).is_err());
    }

    #[test]
    fn a_field_of_a_product_has_three_shapes() {
        assert_eq!(texts(&json!("Бавовна")), ["Бавовна"]);
        assert_eq!(texts(&json!({ "id": 1, "value": { "ua": "Льон", "ru": "Лен" } })), ["Льон"]);
        assert_eq!(texts(&json!([{ "value": { "ua": "S" } }, { "value": "M" }])), ["S", "M"]);
        assert!(texts(&Value::Null).is_empty());
    }

    #[test]
    fn a_name_of_another_dictionary_is_taken() {
        let books = [Book { id: "1".into(), name: "Колір".into(), table: "book_1".into() }];
        assert!(taken(&books, "колір ", None).is_some() && taken(&books, "Колір", Some("1")).is_none());
    }
}
