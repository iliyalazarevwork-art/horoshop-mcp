//! Filter pages that search engines index, and filter presets with their own texts.

use super::{Ctx, Op, texts};
use crate::admin::edit::plan;
use crate::admin::grid;
use crate::admin::kinds;
use crate::admin::list::Query;
use crate::admin::widget::{PAGE_ADDRESS, PRESET_ADDRESS};
use crate::admin::{Edit, Form, NEW, Val};
use crate::error::{Result, bad_args};
use crate::op;
use crate::schema::{Args, DRY, Param, T, opt, req};
use serde_json::{Map, Value, json};

const GROUP: &str = "content";
const FILTERS: &str = "names[filters][]";

const NAME: &[Param] = &[opt("ua", T::Str, ""), opt("ru", T::Str, "")];
const SEO: &[Param] =
    &[opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("seoText", T::Str, "HTML"), opt("h1", T::Str, "")];
const BY_LANG: &[Param] = &[opt("ua", T::Obj(SEO), ""), opt("ru", T::Obj(SEO), "")];

pub const OPS: &[Op] = &[
    op!(Write "horoshop_admin_indexed_filter_create", "Add an indexed filter",
        "Lets search engines index the pages of the chosen filters in one category.",
        "індексація фільтрів seo фільтр індексація фильтров в поиске",
        [
            req("title", T::Str, ""), req("page", T::Id, "Category id or path"),
            req("filters", T::List(&T::Id), "Filter ids or names. A wrong one gives the list"), opt("enabled", T::Bool, "Default true"), DRY,
        ], indexed_create),
    op!(Write "horoshop_admin_indexed_filter_update", "Change an indexed filter",
        "Changes title, category, filters or the switch of an indexed filter.", "змінити індексацію фільтрів изменить индексацию фильтров",
        [req("id", T::Id, "Record id"), opt("title", T::Str, ""), opt("page", T::Id, "Category id or path"), opt("filters", T::List(&T::Id), "The full new list: names or ids of filters"), opt("enabled", T::Bool, ""), DRY],
        indexed_update),
    op!(Write "horoshop_admin_filter_preset_create", "Create a filter page",
        "A page of a category with one filter on, with own address, title and SEO texts. params like «color=8»: the number of the filter value, not the product color id.",
        "сторінка фільтра seo пресет посадкова страница фильтра посадочная",
        [
            req("page", T::Id, "Category id or path"), req("params", T::Str, "The filter as in the address, e.g. color=8"), req("slug", T::Str, "Address of the new page"), req("title", T::Obj(NAME), "ua is required"),
            opt("seo", T::Obj(BY_LANG), ""), opt("enabled", T::Bool, ""), opt("sortorder", T::Int, ""),
            opt("aliasParent", T::Id, "Id of the address node, when the automatic one is wrong"), DRY,
        ], preset_create),
    op!(Write "horoshop_admin_filter_preset_update", "Change a filter page",
        "Changes only the given fields of a filter preset. append/prepend add to the stored SEO texts.", "змінити пресет фільтра изменить страницу фильтра",
        [
            req("id", T::Id, "Preset id"), opt("page", T::Id, "Category id or path"), opt("params", T::Str, "The filter as in the address, e.g. color=8"), opt("slug", T::Str, "New address"), opt("title", T::Obj(NAME), ""),
            opt("seo", T::Obj(BY_LANG), ""), opt("append", T::Obj(BY_LANG), "Added after the stored text"), opt("prepend", T::Obj(BY_LANG), "Added before it"),
            texts::VERBOSE, texts::APPEND_LOSS, opt("enabled", T::Bool, ""), opt("sortorder", T::Int, ""), opt("aliasParent", T::Id, "Id of the address node, when the automatic one is wrong"), DRY,
        ], preset_update),
];

/// The ids of the filters by id or by name.
fn filter_ids(form: &Form, wanted: &[String]) -> Result<Vec<String>> {
    let options = form.select_of(FILTERS).map(|s| s.options.as_slice()).unwrap_or_default();
    let real = || options.iter().filter(|o| o.value.parse::<u32>().is_ok());
    wanted
        .iter()
        .map(|w| {
            let found = real().find(|o| o.value == *w || o.label.trim().to_lowercase() == w.trim().to_lowercase());
            found.map(|o| o.value.clone()).ok_or_else(|| {
                let known: Vec<String> = real().map(|o| format!("{} ({})", o.label.trim(), o.value)).collect();
                bad_args(format!("There is no filter «{w}»")).hint(format!("Filters: {}", known.join(", ")))
            })
        })
        .collect()
}

async fn indexed_edit(c: &Ctx, a: &Args, form: &Form) -> Result<Edit> {
    let mut e = Edit::default();
    if let Some(v) = a.str("title") {
        e.named("title", "names[title]", v);
    }
    if let Some(p) = a.str("page") {
        e.named("page", "names[page]", c.admin().page_by(p).await?.id);
    }
    if a.has("filters") {
        let list = a.strs("filters");
        if list.is_empty() {
            return Err(bad_args("Give at least one filter"));
        }
        e.named("filters", FILTERS, Val::Many(filter_ids(form, &list)?));
    }
    if let Some(v) = a.bool("enabled") {
        e.named("enabled", "names[enabled]", v);
    }
    Ok(e)
}

async fn indexed_create(c: &Ctx, a: &Args) -> Result<Value> {
    a.need("title")?;
    a.need("page")?;
    let kind = kinds::find("indexed_filters")?;
    let t = c.admin().target(kind, NEW, None).await?;
    let mut form = c.admin().form(&t).await?;
    let mut e = indexed_edit(c, a, &form).await?;
    if !a.has("enabled") {
        e.named("enabled", "names[enabled]", true);
    }
    if a.dry() {
        let mut out = plan(&mut form, &e)?.preview(&e);
        out["create"] = json!("indexed filter");
        return Ok(out);
    }
    c.admin().create(kind, None, &e, false).await
}

async fn indexed_update(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("id")?;
    let t = c.admin().target(kinds::find("indexed_filters")?, id, None).await?;
    let form = c.admin().form(&t).await?;
    let e = indexed_edit(c, a, &form).await?;
    if e.is_empty() {
        return Err(bad_args("Nothing to change"));
    }
    let mut out = c.admin().apply(&t, form, &e, a.dry()).await?.0;
    out["id"] = json!(id);
    Ok(out)
}

/// The language id of the form for the two languages of a preset.
fn names(m: Option<&Map<String, Value>>) -> Vec<texts::Text> {
    let Some(m) = m else { return Vec::new() };
    let wrapped: Map<String, Value> = m.iter().map(|(lang, v)| (lang.clone(), json!({ "title": v }))).collect();
    texts::by_lang(Some(&wrapped))
}

/// The fields that a preset create and update share.
async fn preset_edit(c: &Ctx, a: &Args, e: &mut Edit, id: &str, current_page: Option<&str>) -> Result<Vec<texts::Text>> {
    let mut all = names(a.map("title"));
    all.extend(texts::by_lang(a.map("seo")));
    all.iter().for_each(|t| t.put(e, "names"));
    for (key, after) in [("append", true), ("prepend", false)] {
        for text in texts::by_lang(a.map(key)) {
            let field = text.field("names");
            e.names.push((field.clone(), text.short_name()));
            let list = if after { &mut e.append } else { &mut e.prepend };
            list.push((field, text.value.clone()));
            all.push(text);
        }
    }
    let page = match a.str("page") {
        Some(p) => Some(c.admin().page_by(p).await?.id),
        None => None,
    };
    if let Some(p) = &page {
        e.named("page", "names[page]", p.clone());
    }
    for (param, field) in [("params", "names[params]"), ("sortorder", "names[sortorder]")] {
        if let Some(v) = a.get(param) {
            e.named(param, field, crate::schema::text_of(v));
        }
    }
    if let Some(v) = a.bool("enabled") {
        e.named("enabled", "names[enabled]", v);
    }
    let parent = page.as_deref().or(current_page).filter(|p| !p.is_empty());
    if let Some(wanted) = a.str("slug") {
        let parent = parent.ok_or_else(|| bad_args("Give `page` together with `slug`"))?;
        preset_address(c, a, e, wanted, id, parent).await?;
    } else if let Some(node) = a.str("aliasParent") {
        e.named("aliasParent", "names[alias][parent]", node);
    }
    Ok(all)
}

/// A preset keeps its address in its own row. Some stores know only the row of pages.
async fn preset_address(c: &Ctx, a: &Args, e: &mut Edit, wanted: &str, id: &str, page: &str) -> Result<()> {
    if let Some(node) = a.str("aliasParent") {
        e.named("slug", "names[alias][slug]", wanted).named("aliasParent", "names[alias][parent]", node);
        e.blind.push("names[alias][parent]".into());
        return Ok(());
    }
    if texts::address(c, e, "names[alias]", PRESET_ADDRESS, wanted, id, page).await.is_err() {
        texts::address(c, e, "names[alias]", PAGE_ADDRESS, wanted, id, page).await?;
    }
    Ok(())
}

async fn preset_create(c: &Ctx, a: &Args) -> Result<Value> {
    for k in ["page", "params", "slug"] {
        a.need(k)?;
    }
    if a.map("title").and_then(|m| m.get("ua")).and_then(Value::as_str).is_none_or(str::is_empty) {
        return Err(bad_args("title.ua is required"));
    }
    let kind = kinds::find("filter_presets")?;
    let mut e = Edit::default();
    let all = preset_edit(c, a, &mut e, "0", None).await?;
    let mut out = if a.dry() {
        let t = c.admin().target(kind, NEW, None).await?;
        let mut form = c.admin().form(&t).await?;
        let mut out = plan(&mut form, &e)?.preview(&e);
        out["create"] = json!("filter preset");
        out
    } else {
        let mut out = c.admin().create(kind, None, &e, false).await?;
        let id = out["id"].as_str().unwrap_or("").to_string();
        check(c, &id, &mut out).await?;
        out
    };
    texts::warn_lost(c, &all, &mut out).await?;
    Ok(out)
}

/// Adds the stored address and opens it. The list shows the whole address.
async fn check(c: &Ctx, id: &str, out: &mut Value) -> Result<()> {
    let handler = c.admin().handler_of(kinds::find("filter_presets")?).await?;
    let list = c.admin().list(&Query::all(handler).first(2_000)).await?;
    let rows = grid::to_json(&list.rows, &list.headers);
    let row = rows.iter().find(|r| r["id"].as_str() == Some(id));
    let path = row.and_then(texts::row_path).unwrap_or_default();
    if let (Some(o), Value::Object(m)) = (out.as_object_mut(), texts::storefront(c, &path).await) {
        o.extend(m);
    }
    Ok(())
}

async fn preset_update(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.need("id")?;
    let t = c.admin().target(kinds::find("filter_presets")?, id, None).await?;
    let form = c.admin().form(&t).await?;
    let mut e = Edit { allow_placeholder_loss: a.flag("allowPlaceholderLoss"), ..Edit::default() };
    let current = form.get("names[page]").map(String::from);
    let all = preset_edit(c, a, &mut e, id, current.as_deref()).await?;
    if e.is_empty() {
        return Err(bad_args("Nothing to change"));
    }
    let (mut out, after) = c.admin().apply(&t, form, &e, a.dry()).await?;
    out["id"] = json!(id);
    if !a.dry() {
        if a.flag("verbose") {
            out["now"] = texts::full_values(&after, &e);
        }
        if a.has("slug") {
            check(c, id, &mut out).await?;
        }
    }
    texts::warn_lost(c, &all, &mut out).await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_found_by_id_or_name() {
        let form = Form::parse(r#"<form name=editDoc action=/adminLegacy/save.php><select name="names[filters][]" multiple><option value="-1">[ ОБЕРІТЬ ]<option value="5382">Бренд<option value="4508">Цена</select></form>"#).unwrap();
        let ids = filter_ids(&form, &["бренд".to_string(), "4508".to_string()]).unwrap();
        assert_eq!(ids, ["5382", "4508"]);
        assert!(filter_ids(&form, &["-1".to_string()]).unwrap_err().hint.unwrap().contains("Цена (4508)"));
    }

    #[test]
    fn titles_of_a_preset_are_texts() {
        let v = json!({"ua":"A","ru":"B"});
        let fields: Vec<String> = names(v.as_object()).iter().map(|t| t.field("names")).collect();
        assert_eq!(fields, ["names[i18n][3][title]", "names[i18n][1][title]"]);
    }
}
