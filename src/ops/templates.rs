//! Product templates and their fields.

use super::{Ctx, Op};
use crate::admin::books::Book;
use crate::admin::edit::{Edit, Target, plan, report};
use crate::admin::session::CHECKCODE;
use crate::admin::template::{self, Group};
use crate::admin::{Form, Val};
use crate::error::{Error, Kind, Result, bad_args, not_found, rejected, unexpected};
use crate::net::Req;
use crate::net::body::query_encode;
use crate::op;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use serde_json::{Value, json};

const GROUP: &str = "templates";
const SAVER: &str = "/adminLegacy/savers/handlers.php";
const PARAMS: &str = "/adminLegacy/params/ajax.php";
const TEMPLATE: &str = "Template id from horoshop_admin_product_templates";
const KINDS: T = T::Enum(&["input", "select", "checkbox", "number", "textarea", "htmlarea"]);

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_product_templates", "List product templates", "Templates say which characteristics the products of a category have.",
        "шаблони товарів шаблоны характеристики категорії", [], list),
    op!(Read "horoshop_admin_product_template_get", "Read a product template", "The title and settings of a template. Its fields: horoshop_admin_template_schema.",
        "шаблон товару товара", [req("id", T::Id, TEMPLATE)], get),
    op!(Write "horoshop_admin_product_template_set", "Change a product template", "Sets fields of the template form, e.g. {\"handler[title]\":\"…\"}.",
        "перейменувати шаблон переименовать", [req("id", T::Id, TEMPLATE), req("set", T::Map, "Form field → value"), DRY], set),
    op!(Read "horoshop_admin_template_schema", "Fields of a template",
        "Groups and fields: param id, title, API name, type, dictionary. The catalog API drops a characteristic that is not here. ofVariant: the field belongs to a variant.",
        "поля шаблону характеристики характеристика товару", [req("template", T::Id, TEMPLATE)], schema),
    op!(Write "horoshop_admin_template_param_add", "Add or change a template field",
        "A new characteristic of a template; with paramId changes one and keeps the rest. A select needs `book`.",
        "додати характеристику добавить поле шаблон",
        [
            req("template", T::Id, TEMPLATE), req("group", T::Id, "Group id from horoshop_admin_template_schema"), req("title", T::Str, "Label"),
            req("name", T::Str, "API name: a-z, 0-9, _"), req("type", KINDS, "Field type"), opt("book", T::Id, "Dictionary: 370 or book_370"),
            opt("multi", T::Bool, "Several values, select only"), opt("inGrid", T::Bool, "Column in the product list"), opt("paramId", T::Id, "Field to change"), DRY,
        ], param_add),
    op!(Read "horoshop_admin_template_param_books", "Dictionaries for a field", "The dictionaries a select field can use, as `book_<id>`.",
        "довідники для характеристики справочники", [opt("template", T::Id, TEMPLATE)], param_books),
    op!(Destructive "horoshop_admin_template_param_delete", "Delete a template field", "Removes a characteristic. Products of this template lose its values forever.",
        "видалити характеристику удалить поле", [req("template", T::Id, TEMPLATE), req("paramId", T::Id, "Field id from horoshop_admin_template_schema"), DRY], param_delete),
];

fn missing(id: &str) -> Error {
    not_found(format!("There is no template {id}")).hint("horoshop_admin_product_templates shows the ids")
}

fn form_path(id: &str) -> String {
    format!("/adminLegacy/forms/handlers.php?edit={}", query_encode(id))
}

async fn list(c: &Ctx, _: &Args) -> Result<Value> {
    let t = c.admin().templates().await?;
    Ok(json!({ "total": t.len(), "templates": t.iter().map(|t| json!({ "id": t.id, "name": t.name, "table": t.table })).collect::<Vec<_>>() }))
}

/// The first form of the editor page: the title and the settings.
async fn meta(c: &Ctx, id: &str) -> Result<Form> {
    let t = Target { url: Some(form_path(id)), ..Target::default() };
    match c.admin().form(&t).await {
        Ok(f) if f.knows("handler[title]") => Ok(f),
        Ok(_) => Err(missing(id)),
        Err(e) if matches!(e.kind, Kind::NotFound | Kind::UnexpectedPage) => Err(missing(id)),
        Err(e) => Err(e),
    }
}

async fn get(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("id")?;
    let f = meta(c, id).await?;
    let text = |n: &str| f.get(n).unwrap_or("").to_string();
    Ok(json!({
        "id": id, "title": text("handler[title]"), "name": text("handler[name]"), "table": text("handler[table]"),
        "type": f.label("handler[type]"), "fields": f.pairs().into_iter().map(|(n, v)| (n, json!(v))).collect::<serde_json::Map<_, _>>(),
    }))
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("id")?;
    let mut e = Edit::default();
    for (n, v) in a.map("set").into_iter().flatten() {
        // The store finds the data of the template by these.
        if ["action", "handler[id]", "handler[name]", "handler[table]"].contains(&n.as_str()) {
            return Err(bad_args(format!("«{n}» ties the template to its data, it stays as it is")));
        }
        e.set(n.as_str(), text_of(v));
    }
    if e.is_empty() {
        return Err(bad_args("set is empty"));
    }
    let mut form = meta(c, id).await?;
    let p = plan(&mut form, &e)?;
    if a.dry() || p.is_empty() {
        let mut out = p.preview(&e);
        out["dryRun"] = json!(a.dry());
        return Ok(out);
    }
    let r = c.admin().send(Req::post_form(SAVER, &form.pairs()).follow(false)).await?;
    if r.status >= 400 {
        return Err(rejected(format!("The panel did not save the template: HTTP {}", r.status)));
    }
    report(&p, &e, &meta(c, id).await?)
}

/// The groups of a template. An unknown id gives a page without the template.
async fn groups(c: &Ctx, id: &str) -> Result<Vec<Group>> {
    let page = c.admin().page(format!("{}&checkcode={CHECKCODE}", form_path(id))).await?;
    let found = template::parse(&page);
    if found.is_empty() && !page.contains("handler[title]") {
        return Err(missing(id));
    }
    Ok(found)
}

async fn schema(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("template")?;
    Ok(json!({ "template": id, "groups": template::to_json(&groups(c, id).await?) }))
}

async fn param_books(c: &Ctx, _: &Args) -> Result<Value> {
    let books = c.admin().books().await?;
    Ok(json!({ "total": books.len(), "books": books.iter().map(|b| json!({ "value": b.table, "label": b.name })).collect::<Vec<_>>() }))
}

/// `370`, `book_370` or `book_measurement_units`.
fn book_of<'a>(books: &'a [Book], wanted: &str) -> Result<&'a Book> {
    let w = wanted.trim();
    books
        .iter()
        .find(|b| b.table == w || b.id == w || format!("book_{}", b.id) == w)
        .ok_or_else(|| bad_args(format!("There is no dictionary «{wanted}»")).hint("horoshop_admin_template_param_books"))
}

/// The form of one field as the panel draws it. `0` gives the empty form.
/// Some names end with a stray quote in the markup.
fn param_form(html: &str) -> Form {
    let mut f = Form::fragment(html);
    let clean = |n: &mut String| n.truncate(n.trim_end_matches('\'').len());
    f.fields.iter_mut().for_each(|x| clean(&mut x.name));
    f.checks.iter_mut().for_each(|x| clean(&mut x.name));
    f.selects.iter_mut().for_each(|x| clean(&mut x.name));
    f
}

async fn load_param(c: &Ctx, template: &str, param: &str) -> Result<Form> {
    let f = [("action", "showParamConfigForm"), ("hid", template), ("pid", param), ("checkcode", CHECKCODE)];
    let r = c.admin().post_form(PARAMS, &f).await?.done("The field form")?;
    let html = r.response["html"].as_str().ok_or_else(|| unexpected("The panel gave no form of the field"))?;
    Ok(param_form(html))
}

fn flag_field(form: &mut Form, name: &str, on: bool) {
    form.drop_field(|n| n == name);
    if on {
        form.set(name, &Val::from("1"));
    }
}

fn is_on(form: &Form, name: &str) -> bool {
    form.get(name).is_some_and(|v| v != "0")
}

struct Wanted<'a> {
    title: &'a str,
    name: &'a str,
    group: &'a str,
    kind: &'a str,
    book: Option<&'a Book>,
    multi: Option<bool>,
    in_grid: Option<bool>,
}

/// Puts the wanted values into the form of the panel and lists what changes.
fn fill(form: &mut Form, w: &Wanted, new: bool) -> Vec<Value> {
    let mut changes = Vec::new();
    let mut put = |form: &mut Form, field: &str, label: &str, to: &str| {
        let from = form.get(&format!("param[0][{field}]")).map(String::from);
        if new || from.as_deref() != Some(to) {
            changes.push(json!({ "field": label, "from": if new { None } else { from }, "to": to }));
        }
        form.set(&format!("param[0][{field}]"), &Val::from(to));
    };
    put(form, "title", "title", w.title);
    put(form, "name", "name", w.name);
    put(form, "group", "group", w.group);
    put(form, "type", "type", w.kind);
    if let Some(b) = w.book {
        put(form, "table", "book", &b.table);
    }
    for (field, label, wanted) in [("multi", "multi", w.multi), ("in_grid", "inGrid", w.in_grid)] {
        let name = format!("param[0][{field}]");
        let now = is_on(form, &name);
        let Some(on) = wanted else { continue };
        if now != on {
            changes.push(json!({ "field": label, "from": now, "to": on }));
        }
        flag_field(form, &name, on);
    }
    changes
}

fn check_name(name: &str) -> Result<()> {
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        return Ok(());
    }
    Err(bad_args(format!("The name «{name}» must have only a-z, 0-9 and _")))
}

fn fields_of(groups: &[Group]) -> impl Iterator<Item = &template::Field> {
    groups.iter().flat_map(|g| &g.fields)
}

async fn param_add(c: &Ctx, a: &Args) -> Result<Value> {
    let (id, group, kind) = (a.need("template")?, a.need("group")?, a.need("type")?);
    let (title, name) = (a.need("title")?.trim(), a.need("name")?.trim());
    check_name(name)?;
    if title.is_empty() {
        return Err(bad_args("The title is empty"));
    }
    let param = a.str("paramId").filter(|p| *p != "0");
    let found = groups(c, id).await?;
    if !found.iter().any(|g| g.id == group) {
        let list: Vec<String> = found.iter().map(|g| format!("{} ({})", g.id, g.title)).collect();
        return Err(bad_args(format!("The template has no group {group}")).hint(format!("Groups: {}", list.join(", "))));
    }
    if let Some(p) = param
        && !fields_of(&found).any(|f| f.id == p)
    {
        return Err(not_found(format!("The template {id} has no field {p}")).hint("horoshop_admin_template_schema"));
    }
    if let Some(f) = fields_of(&found).find(|f| f.name == name && Some(f.id.as_str()) != param) {
        return Err(rejected(format!("The template has the name «{name}» already: field {} «{}»", f.id, f.title)));
    }
    let books = if a.str("book").is_some() { c.admin().books().await? } else { Vec::new() };
    let book = a.str("book").map(|b| book_of(&books, b)).transpose()?;
    let mut form = load_param(c, id, param.unwrap_or("0")).await?;
    if kind == "select" && book.is_none() && form.get("param[0][table]").is_none_or(|t| !t.starts_with("book_")) {
        return Err(bad_args("A select needs a dictionary: pass book").hint("horoshop_admin_template_param_books"));
    }
    if kind != "select" && book.is_some() {
        return Err(bad_args("book works with type select only"));
    }
    let wanted = Wanted { title, name, group, kind, book, multi: a.bool("multi"), in_grid: a.bool("inGrid") };
    let changes = fill(&mut form, &wanted, param.is_none());
    let mut out = json!({ "dryRun": a.dry(), "template": id, "changes": changes });
    if a.dry() || changes.is_empty() {
        return Ok(out);
    }
    c.admin().post_form(PARAMS, &form.pairs()).await?.done("The field was not saved")?;
    let after = groups(c, id).await?;
    let saved = after.iter().find_map(|g| g.fields.iter().find(|f| f.name == name).map(|f| (g.id.as_str(), f)));
    let ok = saved.is_some_and(|(g, f)| g == group && f.title == title && book.is_none_or(|b| f.book.as_deref() == Some(b.name.as_str())));
    let Some((_, f)) = saved.filter(|_| ok) else {
        return Err(Error::new(Kind::NotSaved, "The store said OK, but the template does not have the field as asked").details(template::to_json(&after)));
    };
    out["saved"] = json!(true);
    out["paramId"] = json!(f.id);
    Ok(out)
}

async fn param_delete(c: &Ctx, a: &Args) -> Result<Value> {
    let (id, param) = (a.need("template")?, a.need("paramId")?);
    let before = groups(c, id).await?;
    let Some(field) = fields_of(&before).find(|f| f.id == param) else {
        return Ok(json!({ "dryRun": a.dry(), "template": id, "paramId": param, "deleted": false, "alreadyGone": true }));
    };
    let mut out = json!({ "dryRun": a.dry(), "template": id, "field": { "id": field.id, "title": field.title, "name": field.name, "type": field.kind } });
    if a.dry() {
        out["warning"] = json!("Products of this template lose the values of this field. No way back");
        return Ok(out);
    }
    let r = c.admin().send(Req::get(format!("{SAVER}?paramdel={}&checkcode={CHECKCODE}", query_encode(param))).follow(false)).await?;
    if r.status >= 400 {
        return Err(rejected(format!("The panel refused to delete the field: HTTP {}", r.status)));
    }
    let after = groups(c, id).await?;
    if fields_of(&after).any(|f| f.id == param) {
        return Err(rejected(format!("The store kept the field «{}»", field.title)));
    }
    let lost: Vec<&str> = fields_of(&before).filter(|f| f.id != param && !fields_of(&after).any(|x| x.id == f.id)).map(|f| f.title.as_str()).collect();
    out["deleted"] = json!(true);
    if !lost.is_empty() {
        out["warning"] = json!(format!("Other fields are gone too: {}", lost.join(", ")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str =
        "<input type=hidden name='action' value='saveParam'><input name=param[0][title] value='Розмір'><input name=param[0][name] value='rozmir'>
        <select name='param[0][group]'><option value='1' selected>A</select><input type=checkbox name=param[0][in_grid]' value='1'>
        <select name='param[0][type]'><option value='select' selected>S</select><select name='param[0][table]'><option value='book_1' selected>x</select>
        <input type='checkbox' name='param[0][multi]' value='1' checked><textarea name='param[0][comment]'>note</textarea>";

    #[test]
    fn a_change_keeps_what_was_not_asked() {
        let mut f = param_form(FORM);
        let w = Wanted { title: "Розміри", name: "rozmir", group: "1", kind: "select", book: None, multi: None, in_grid: Some(true) };
        let changes = fill(&mut f, &w, false);
        assert_eq!(changes, [json!({ "field": "title", "from": "Розмір", "to": "Розміри" }), json!({ "field": "inGrid", "from": false, "to": true })]);
        let sent = f.pairs();
        for (n, v) in [("param[0][table]", "book_1"), ("param[0][multi]", "1"), ("param[0][comment]", "note"), ("param[0][in_grid]", "1")] {
            assert!(sent.contains(&(n.into(), v.into())), "{n}");
        }
    }

    #[test]
    fn a_name_is_latin() {
        assert!(check_name("zz_1").is_ok() && check_name("Матеріал").is_err() && check_name("").is_err());
    }
}
