//! Blog articles.

use super::{Ctx, Op, images, texts};
use crate::admin::edit::plan;
use crate::admin::grid::{self, Column};
use crate::admin::kinds;
use crate::admin::list::Query;
use crate::admin::pages::Page;
use crate::admin::widget::PAGE_ADDRESS;
use crate::admin::{Edit, Form, NEW};
use crate::error::{Result, bad_args, not_found};
use crate::net::File;
use crate::op;
use crate::schema::{Args, DRY, Param, T, opt, req};
use serde_json::{Value, json};

const GROUP: &str = "content";
const RUBRIC: &str = "names[parent]";
/// The blog page of a store has one of these names.
const BLOG_NAMES: [&str; 3] = ["Блог", "Blog", "Блоґ"];

const RU: &[Param] = &[
    opt("title", T::Str, ""),
    opt("announce", T::Str, ""),
    opt("text", T::Str, ""),
    opt("h1", T::Str, ""),
    opt("seoTitle", T::Str, ""),
    opt("seoKeywords", T::Str, ""),
    opt("seoDescription", T::Str, ""),
];
const BODY: &[Param] = &[opt("text", T::Str, ""), opt("announce", T::Str, "")];
const SPLICE: &[Param] = &[opt("text", T::Str, ""), opt("announce", T::Str, ""), opt("ru", T::Obj(BODY), "")];

pub const OPS: &[Op] = &[
    op!(Write "horoshop_admin_blog_post_create", "Write a blog article",
        "Creates an article with texts, date and cover, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian. Published unless active:false.",
        "стаття блог новина написати статья блога новость написать",
        [
            req("title", T::Str, ""), opt("announce", T::Str, "Short text of the list"), opt("text", T::Str, "Body HTML"), opt("h1", T::Str, ""),
            opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("ru", T::Obj(RU), "The same texts in Russian"),
            opt("slug", T::Str, "Default: from the title"), opt("date", T::Str, "YYYY-MM-DD"), opt("active", T::Bool, "Default true"),
            opt("promo", T::Bool, "Marks the article as a sale, «Акція»"), opt("disallowComments", T::Bool, "Readers cannot comment"),
            opt("cover", T::Obj(images::SOURCE), "Cover, about 1200x400. Not WEBP"), opt("image", T::Obj(images::SOURCE), "Preview, about 1200x800"),
            opt("rubric", T::Id, "Id or path of the section. Default: the blog"), opt("parent", T::Id, "Same as rubric"), texts::PAYLOAD, DRY,
        ], post_create),
    op!(Write "horoshop_admin_blog_post_update", "Change a blog article",
        "Changes only the given fields. append/prepend add to the stored body or announce. The article stays in its section unless rubric is given.",
        "змінити статтю блог изменить статью",
        [
            req("id", T::Id, "Article id"), opt("title", T::Str, ""), opt("announce", T::Str, ""), opt("text", T::Str, ""), opt("h1", T::Str, ""),
            opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("ru", T::Obj(RU), "The same texts in Russian"),
            opt("slug", T::Str, ""), opt("date", T::Str, "YYYY-MM-DD"), opt("active", T::Bool, ""), opt("promo", T::Bool, "Marks the article as a sale, «Акція»"), opt("disallowComments", T::Bool, "Readers cannot comment"),
            opt("cover", T::Obj(images::SOURCE), "Not WEBP"), opt("image", T::Obj(images::SOURCE), ""),
            opt("rubric", T::Id, "Moves the article"), opt("parent", T::Id, "Same as rubric"),
            opt("append", T::Obj(SPLICE), "Added after the stored text"), opt("prepend", T::Obj(SPLICE), "Added before it"),
            texts::VERBOSE, texts::APPEND_LOSS, texts::PAYLOAD, DRY,
        ], post_update),
];

const FLAGS: &[(&str, &str)] = &[("date", "date"), ("active", "act"), ("promo", "promo"), ("disallowComments", "disallow_comments")];
const PICTURES: &[(&str, &str)] = &[("cover", "cover"), ("image", "img")];

async fn pictures(c: &Ctx, a: &Args) -> Result<Vec<(&'static str, &'static str, File)>> {
    let mut out = Vec::new();
    for (param, field) in PICTURES {
        let Some(source) = a.obj(param) else { continue };
        let file = images::load(c, &source, param, false).await?;
        // The blog keeps a WEBP as a broken file.
        if file.content_type.contains("webp") {
            return Err(bad_args(format!("{param}: the blog does not take WEBP. Use PNG or JPEG")));
        }
        out.push((*param, *field, file));
    }
    Ok(out)
}

fn put_pictures(e: &mut Edit, files: Vec<(&'static str, &'static str, File)>) {
    for (param, field, file) in files {
        let input = format!("names[{field}][file]");
        e.names.push((input.clone(), param.to_string()));
        e.files.push((input, file));
    }
}

fn put_flags(a: &Args, e: &mut Edit) {
    for (param, field) in FLAGS {
        let Some(v) = a.get(param) else { continue };
        let v = match v {
            Value::Bool(b) => if *b { "1" } else { "0" }.to_string(),
            v => crate::schema::text_of(v),
        };
        e.named(*param, format!("names[{field}]"), v);
    }
}

async fn rubric(c: &Ctx, a: &Args) -> Result<Option<Page>> {
    match a.str("rubric").or(a.str("parent")) {
        Some(key) => Ok(Some(c.admin().page_by(key).await?)),
        None => Ok(None),
    }
}

async fn blog_page(c: &Ctx) -> Result<Page> {
    for name in BLOG_NAMES {
        if let Ok(p) = c.admin().page_by(name).await {
            return Ok(p);
        }
    }
    Err(not_found("This store has no page «Блог»").hint("Give `rubric`: horoshop_pages_export shows the ids"))
}

/// The row of an article in the list of all articles: its section and address are true there.
struct Listed {
    section: Option<String>,
    path: Option<String>,
}

/// The column of sections is the one that offers the sections as choices.
fn section_of(columns: &[Column], rubric: &str) -> Option<String> {
    columns.iter().find(|col| col.options.iter().any(|(id, _)| id == rubric)).map(|col| col.label.clone())
}

async fn listed(c: &Ctx, id: &str, rubric: Option<&str>) -> Result<Listed> {
    let handler = c.admin().handler_of(kinds::find("blog_posts")?).await?;
    let l = c.admin().list(&Query::all(handler).first(2_000)).await?;
    let section_column = rubric.and_then(|r| {
        let header = section_of(&l.columns, r)?;
        let label = l.columns.iter().find(|col| col.label == header)?.options.iter().find(|(v, _)| v == r)?.1.clone();
        Some((header, label))
    });
    let rows = grid::to_json(&l.rows, &l.headers);
    let row = rows.iter().find(|r| r["id"].as_str() == Some(id));
    let Some(row) = row else { return Ok(Listed { section: None, path: None }) };
    let path = texts::row_path(row);
    let section = section_column.filter(|(header, label)| row[header.as_str()] == label.as_str()).map(|(_, label)| label);
    Ok(Listed { section, path })
}

/// Adds the address and the proof that the article is in its section.
async fn check(c: &Ctx, id: &str, moved: Option<&Page>, out: &mut Value) -> Result<()> {
    let row = listed(c, id, moved.map(|p| p.id.as_str())).await?;
    if let Some(p) = moved {
        out["rubric"] = json!({ "id": p.id, "title": p.title, "confirmed": row.section.is_some() });
    }
    let Some(path) = row.path else { return Ok(()) };
    if let (Some(o), Value::Object(m)) = (out.as_object_mut(), texts::storefront(c, &path).await) {
        o.extend(m);
    }
    Ok(())
}

async fn post_create(c: &Ctx, a: &Args) -> Result<Value> {
    let a = &texts::payload(a, "horoshop_admin_blog_post_create")?;
    let title = a.need("title")?;
    let all = texts::top_and_blocks(a);
    let files = pictures(c, a).await?;
    let section = match rubric(c, a).await? {
        Some(p) => p,
        None => blog_page(c).await?,
    };
    let mut e = Edit::default();
    all.iter().for_each(|t| t.put(&mut e, "names"));
    put_flags(a, &mut e);
    if !a.has("active") {
        e.named("active", "names[act]", "1");
    }
    e.named("rubric", RUBRIC, section.id.clone());
    // The form shows a wrong section, so the list proves it.
    e.blind.push(RUBRIC.into());
    let slug = texts::address(c, &mut e, "names[name]", PAGE_ADDRESS, a.str("slug").unwrap_or(title), "0", &section.id).await?;
    put_pictures(&mut e, files);

    let kind = kinds::find("blog_posts")?;
    if a.dry() {
        let t = c.admin().target(kind, NEW, Some(&section.id)).await?;
        let mut form = c.admin().form(&t).await?;
        let mut out = plan(&mut form, &e)?.preview(&e);
        out["create"] = json!("blog article");
        out["rubric"] = json!({ "id": section.id, "title": section.title });
        out["slug"] = json!(slug);
        texts::warn_lost(c, &all, &mut out).await?;
        return Ok(out);
    }
    let mut out = c.admin().create(kind, Some(&section.id), &e, false).await?;
    let id = out["id"].as_str().unwrap_or("").to_string();
    out["created"] = json!(true);
    check(c, &id, Some(&section), &mut out).await?;
    texts::warn_lost(c, &all, &mut out).await?;
    Ok(out)
}

fn splices(a: &Args, form_edit: &mut Edit) -> Vec<texts::Text> {
    let mut all = Vec::new();
    for (key, after) in [("append", true), ("prepend", false)] {
        let Some(block) = a.obj(key) else { continue };
        for text in texts::top_and_blocks(&block) {
            let field = text.field("names");
            form_edit.names.push((field.clone(), text.short_name()));
            let list = if after { &mut form_edit.append } else { &mut form_edit.prepend };
            list.push((field, text.value.clone()));
            all.push(text);
        }
    }
    all
}

async fn post_update(c: &Ctx, a: &Args) -> Result<Value> {
    let a = &texts::payload(a, "horoshop_admin_blog_post_update")?;
    let id = a.need("id")?;
    let mut all = texts::top_and_blocks(a);
    let files = pictures(c, a).await?;
    let moved = rubric(c, a).await?;
    let kind = kinds::find("blog_posts")?;
    let t = c.admin().target(kind, id, None).await?;
    let form: Form = c.admin().form(&t).await?;
    let mut e = Edit { allow_placeholder_loss: a.flag("allowPlaceholderLoss"), hold: vec![RUBRIC.into()], ..Edit::default() };
    all.iter().for_each(|t| t.put(&mut e, "names"));
    all.extend(splices(a, &mut e));
    put_flags(a, &mut e);
    if let Some(p) = &moved {
        e.named("rubric", RUBRIC, p.id.clone());
        e.blind.push(RUBRIC.into());
    }
    if let Some(wanted) = a.str("slug") {
        let parent = match &moved {
            Some(p) => p.id.clone(),
            None => blog_page(c).await?.id,
        };
        texts::address(c, &mut e, "names[name]", PAGE_ADDRESS, wanted, id, &parent).await?;
    }
    put_pictures(&mut e, files);
    if e.is_empty() {
        return Err(bad_args("Nothing to change"));
    }
    let shown = |f: &Form| ["cover", "img"].map(|n| images::stored(f, &format!("names[{n}]")));
    let before = shown(&form);
    let (mut out, after) = c.admin().apply(&t, form, &e, a.dry()).await?;
    out["id"] = json!(id);
    if !a.dry() {
        let now = shown(&after);
        for ((param, _), (was, is)) in PICTURES.iter().zip(before.iter().zip(&now)) {
            if a.has(param) {
                out[*param] = json!({ "was": was, "now": is, "changed": was != is });
            }
        }
        if a.flag("verbose") {
            out["now"] = texts::full_values(&after, &e);
        }
        if moved.is_some() || a.has("slug") {
            check(c, id, moved.as_ref(), &mut out).await?;
        }
    }
    texts::warn_lost(c, &all, &mut out).await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_get_the_values_of_the_form() {
        let a = Args(json!({"active":false,"promo":true,"date":"2026-01-02"}).as_object().unwrap().clone());
        let mut e = Edit::default();
        put_flags(&a, &mut e);
        let got: Vec<(&str, String)> = e.set.iter().map(|(n, v)| (n.as_str(), format!("{v:?}"))).collect();
        assert_eq!(got.len(), 3);
        assert!(got[1].0 == "names[act]" && got[1].1.contains('0'));
    }
}
