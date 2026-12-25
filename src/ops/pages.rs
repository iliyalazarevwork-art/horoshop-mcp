//! Pages and categories: read them, change their texts, create them with an address.

use super::{Ctx, Op, images, texts};
use crate::admin::edit::{Target, plan};
use crate::admin::kinds;
use crate::admin::pages::Page;
use crate::admin::widget::PAGE_ADDRESS;
use crate::admin::{Edit, Form, NEW};
use crate::error::{Result, bad_args};
use crate::html;
use crate::op;
use crate::schema::{Args, DRY, Param, T, opt, req};
use serde_json::{Map, Value, json};

const GROUP: &str = "content";
const TEMPLATE: &str = "names[handler]";
/// A text page of the panel, when its label is in another language.
const TEXT_PAGE: &str = "201";
const HOME: &str = "1";

const SEO: &[Param] = &[
    opt("title", T::Str, ""),
    opt("seo_title", T::Str, ""),
    opt("seo_keywords", T::Str, ""),
    opt("seo_description", T::Str, ""),
    opt("h1", T::Str, ""),
    opt("text", T::Str, "Body HTML. A category has its SEO text here"),
];
const LANGUAGES: &[Param] =
    &[opt("ua", T::Obj(SEO), ""), opt("ru", T::Obj(SEO), ""), opt("en", T::Obj(SEO), ""), opt("pl", T::Obj(SEO), ""), opt("ro", T::Obj(SEO), "")];

const PAGE_RU: &[Param] = &[
    opt("title", T::Str, ""),
    opt("seoTitle", T::Str, ""),
    opt("seoKeywords", T::Str, ""),
    opt("seoDescription", T::Str, ""),
    opt("h1", T::Str, ""),
    opt("text", T::Str, ""),
];
const CATEGORY_RU: &[Param] = &[
    opt("title", T::Str, ""),
    opt("seoTitle", T::Str, ""),
    opt("seoKeywords", T::Str, ""),
    opt("seoDescription", T::Str, ""),
    opt("h1", T::Str, ""),
    opt("seoText", T::Str, ""),
];
const SEO_TEXT: &[Param] = &[opt("seoText", T::Str, ""), opt("ru", T::Obj(&[opt("seoText", T::Str, "")]), "")];

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_page_get", "Read a page or a category",
        "Address, template and texts by language of one page or category. id «addnew» gives the templates for a new one.",
        "сторінка категорія seo текст страница категория",
        [req("id", T::Id, "Id, path like «Каталог / Одяг», or addnew"), opt("parent", T::Id, "Only with addnew")], page_get),
    op!(Write "horoshop_admin_page_seo_set", "Set the texts of a page",
        "Title, H1, SEO fields and body of a page or category by language. append/prepend add to the stored text without sending it again.",
        "сео мета заголовок опис текст сторінки категорії описание страницы",
        [
            req("id", T::Id, "Page or category id"), opt("parent", T::Id, "Found by itself"),
            opt("langs", T::Obj(LANGUAGES), "New values"), opt("append", T::Obj(LANGUAGES), "Added after the stored value"),
            opt("prepend", T::Obj(LANGUAGES), "Added before it"),
            texts::VERBOSE, texts::APPEND_LOSS, texts::PAYLOAD, DRY,
        ], page_seo_set),
    op!(Write "horoshop_admin_page_create", "Create a text page",
        "Creates an info page with a working address and body, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian.",
        "створити сторінку создать страницу доставка оплата про нас",
        [
            opt("parent", T::Id, "Id or path. Default: the home page"), req("title", T::Str, ""), opt("slug", T::Str, "Default: from the title"),
            opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("h1", T::Str, ""),
            opt("text", T::Str, "Body HTML"), opt("ru", T::Obj(PAGE_RU), "The same texts in Russian"), opt("inMenu", T::Bool, "In the menu of the site"),
            opt("template", T::Id, "Template id or label. Default: text page"), DRY,
        ], page_create),
    op!(Write "horoshop_admin_category_create", "Create a catalog category",
        "Creates a category with SEO texts, address, cover and flags, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian.",
        "створити категорію розділ создать категорию раздел каталогу",
        [
            req("parent", T::Id, "Id or path of the parent"), req("title", T::Str, ""), opt("slug", T::Str, "Default: from the title"),
            opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("h1", T::Str, ""),
            opt("seoText", T::Str, "HTML"), opt("ru", T::Obj(CATEGORY_RU), "The same texts in Russian"), opt("discount", T::Str, "Percent"), opt("inPopularMenu", T::Bool, "A popular category"),
            opt("showNav", T::Bool, "Links to the subcategories"), opt("showPagesOnly", T::Bool, "Subcategories only"), opt("listView", T::Str, "1: products as a list, 0: as tiles"), opt("inMenu", T::Bool, "In the menu of the site"),
            opt("template", T::Id, "Template id or label. Default: the catalog product template"),
            opt("cover", T::Obj(images::SOURCE), "Picture"), DRY,
        ], category_create),
    op!(Write "horoshop_admin_category_update", "Change a category",
        "Changes only the given fields of a category: texts, address (the store adds the redirect), flags, cover.",
        "змінити категорію изменить категорию обкладинка обложка знижка скидка",
        [
            req("id", T::Id, "Category id"), opt("parent", T::Id, "Found by itself"), opt("title", T::Str, ""), opt("slug", T::Str, "New address"),
            opt("seoTitle", T::Str, ""), opt("seoKeywords", T::Str, ""), opt("seoDescription", T::Str, ""), opt("h1", T::Str, ""),
            opt("seoText", T::Str, "HTML"), opt("ru", T::Obj(CATEGORY_RU), "The same texts in Russian"), opt("discount", T::Str, "Percent"), opt("inPopularMenu", T::Bool, "A popular category"),
            opt("showNav", T::Bool, "Links to the subcategories"), opt("showPagesOnly", T::Bool, "Subcategories only"), opt("listView", T::Str, "1: products as a list, 0: as tiles"), opt("inMenu", T::Bool, "In the menu of the site"),
            opt("cover", T::Obj(images::SOURCE), "New picture"),
            opt("append", T::Obj(SEO_TEXT), "Added after the stored SEO text"), opt("prepend", T::Obj(SEO_TEXT), "Added before it"),
            texts::VERBOSE, texts::APPEND_LOSS, texts::PAYLOAD, DRY,
        ], category_update),
];

/// The extra block of a page. A category with its own template keeps it in `extra_parent`.
fn block_of(form: &Form, tail: &str) -> Option<&'static str> {
    ["extra_parent", "extra"].into_iter().find(|ns| form.knows(&format!("{ns}{tail}")))
}

/// The body field of a language. A text page has `text`, a category `seo_text`.
fn body_field(form: &Form, lang: u8, prefer: &str) -> Option<String> {
    let other = if prefer == "text" { "seo_text" } else { "text" };
    [prefer, other].iter().find_map(|raw| {
        let tail = format!("[i18n][{lang}][{raw}]");
        Some(format!("{}{tail}", block_of(form, &tail)?))
    })
}

/// The form field of a text on an existing page.
fn field_of(form: &Form, t: &texts::Text) -> Result<String> {
    if !t.is_body() {
        return Ok(t.field("names"));
    }
    body_field(form, t.id, t.raw).ok_or_else(|| bad_args(format!("The template of this page has no body text for «{}»", t.lang)))
}

async fn open(c: &Ctx, id: &str, parent: Option<&str>) -> Result<(Target, Form)> {
    let t = c.admin().target(kinds::find("pages")?, id, parent).await?;
    let form = c.admin().form(&t).await?;
    Ok((t, form))
}

async fn id_of(c: &Ctx, key: &str) -> Result<String> {
    if key == NEW || key.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(key.to_string());
    }
    Ok(c.admin().page_by(key).await?.id)
}

async fn page_get(c: &Ctx, a: &Args) -> Result<Value> {
    let id = id_of(c, a.need("id")?).await?;
    if id == NEW {
        let t = c.admin().target(kinds::find("pages")?, NEW, Some(a.str("parent").unwrap_or(HOME))).await?;
        let list: Vec<Value> = template_options(&c.admin().page(t.path()).await?).iter().map(Template::to_json).collect();
        return Ok(json!({ "templates": list }));
    }
    let ((_, form), langs) = {
        let (page, langs) = tokio::join!(open(c, &id, a.str("parent")), c.admin().languages());
        (page?, langs?)
    };
    let mut texts_by_lang = Map::new();
    let mut off = Vec::new();
    for l in &langs {
        let mut block = Map::new();
        let names = ["title", "h1_title", "seo_title", "seo_keywords", "seo_description"].map(|raw| (raw, Some(format!("names[i18n][{}][{raw}]", l.id))));
        let body = ["text", "seo_text"].map(|raw| {
            let tail = format!("[i18n][{}][{raw}]", l.id);
            (raw, block_of(&form, &tail).map(|ns| format!("{ns}{tail}")))
        });
        for (raw, field) in names.into_iter().chain(body) {
            let Some(v) = field.and_then(|f| form.get(&f).map(str::to_string)).filter(|v| !v.is_empty()) else { continue };
            block.insert(if raw == "h1_title" { "h1" } else { raw }.into(), json!(v));
        }
        if block.is_empty() {
            continue;
        }
        if !l.enabled {
            off.push(l.code);
        }
        texts_by_lang.insert(l.code.into(), Value::Object(block));
    }
    let slug = form.get("names[name][slug]").unwrap_or("");
    let mut out = json!({
        "id": id, "slug": slug, "template": { "id": form.get(TEMPLATE), "label": form.label(TEMPLATE) },
        "inMenu": form.show("names[inmenu]").map(|v| v == "1"), "langs": texts_by_lang,
    });
    if !slug.is_empty() {
        out["url"] = json!(format!("{}/{slug}/", c.store().http.base()));
    }
    if !off.is_empty() {
        out["languagesOff"] = json!(off);
    }
    Ok(out)
}

async fn page_seo_set(c: &Ctx, a: &Args) -> Result<Value> {
    let a = &texts::payload(a, "horoshop_admin_page_seo_set")?;
    let id = id_of(c, a.need("id")?).await?;
    let (set, more, less) = (texts::by_lang(a.map("langs")), texts::by_lang(a.map("append")), texts::by_lang(a.map("prepend")));
    if set.is_empty() && more.is_empty() && less.is_empty() {
        return Err(bad_args("Give langs, append or prepend"));
    }
    let (t, form) = open(c, &id, a.str("parent")).await?;
    let mut e = Edit { allow_placeholder_loss: a.flag("allowPlaceholderLoss"), ..Edit::default() };
    for text in &set {
        e.named(text.short_name(), field_of(&form, text)?, text.value.clone());
    }
    for (list, after) in [(&more, true), (&less, false)] {
        for text in list {
            let field = field_of(&form, text)?;
            e.names.push((field.clone(), text.short_name()));
            let target = if after { &mut e.append } else { &mut e.prepend };
            target.push((field, text.value.clone()));
        }
    }
    let (mut out, after) = c.admin().apply(&t, form, &e, a.dry()).await?;
    out["id"] = json!(id);
    if a.flag("verbose") && !a.dry() {
        out["now"] = texts::full_values(&after, &e);
    }
    texts::warn_lost(c, &[set, more, less].concat(), &mut out).await?;
    Ok(out)
}

/// One choice of the template of a page.
struct Template {
    group: String,
    id: String,
    label: String,
}

impl Template {
    fn to_json(&self) -> Value {
        json!({ "id": self.id, "label": self.label, "group": self.group })
    }
}

/// The choices of `names[handler]` with their groups.
fn template_options(page: &str) -> Vec<Template> {
    let Some(select) = html::tags(page).find(|t| t.opens("select") && t.raw_attr("name") == Some(TEMPLATE)) else { return Vec::new() };
    let body = html::inner(page, &select);
    let tags: Vec<_> = html::tags(body).collect();
    let mut group = String::new();
    let mut out = Vec::new();
    for (i, t) in tags.iter().enumerate() {
        if t.opens("optgroup") {
            group = t.attr("label").unwrap_or_default().into_owned();
        }
        if !t.opens("option") {
            continue;
        }
        let end = tags.get(i + 1).map_or(body.len(), |n| n.start);
        let id = t.attr("value").unwrap_or_default().into_owned();
        if id.parse::<u32>().is_ok_and(|n| n > 0) {
            out.push(Template { group: group.clone(), id, label: html::text(&body[t.end..end]) });
        }
    }
    out
}

fn has(text: &str, parts: &[&str]) -> bool {
    let t = text.to_lowercase();
    parts.iter().any(|p| t.contains(p))
}

/// The labels depend on the language of the panel, so the group counts too.
fn choose<'a>(list: &'a [Template], wanted: Option<&str>, category: bool) -> Result<&'a Template> {
    let catalog = |t: &&Template| has(&t.group, &["катал", "catalog"]) || has(&t.label, &["катал", "catalog"]);
    let found = match wanted {
        Some(w) => list.iter().find(|t| t.id == w || t.label.to_lowercase() == w.to_lowercase()),
        None if category => list.iter().filter(catalog).find(|t| has(&t.label, &["товар", "product"])).or_else(|| list.iter().find(catalog)),
        None => list.iter().find(|t| has(&t.label, &["текстов", "text page", "text"])).or_else(|| list.iter().find(|t| t.id == TEXT_PAGE)),
    };
    found.ok_or_else(|| {
        let known: Vec<String> = list.iter().map(|t| format!("{} ({})", t.label, t.id)).collect();
        bad_args("There is no such template").hint(format!("Give `template`: {}", known.join(", ")))
    })
}

/// Flags of the extra block of a category.
const FLAGS: &[(&str, &str)] =
    &[("discount", "discount"), ("inPopularMenu", "in_popular_menu"), ("showNav", "show_nav"), ("showPagesOnly", "show_pages_only"), ("listView", "list_view")];

/// What goes into the extra block: body texts, flags and the cover.
struct Extra {
    bodies: Vec<texts::Text>,
    flags: Vec<(&'static str, &'static str, String)>,
    cover: Option<crate::net::File>,
}

impl Extra {
    async fn read(c: &Ctx, a: &Args, texts: &[texts::Text]) -> Result<Extra> {
        let flags = FLAGS.iter().filter_map(|(k, f)| Some((*k, *f, crate::schema::text_of(a.get(k)?)))).collect();
        let cover = match a.obj("cover") {
            Some(source) => Some(images::load(c, &source, "cover", false).await?),
            None => None,
        };
        Ok(Extra { bodies: texts.iter().filter(|t| t.is_body()).cloned().collect(), flags, cover })
    }

    fn is_empty(&self) -> bool {
        self.bodies.is_empty() && self.flags.is_empty() && self.cover.is_none()
    }

    fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = self.bodies.iter().map(texts::Text::short_name).chain(self.flags.iter().map(|f| f.0.to_string())).collect();
        if let Some(f) = &self.cover {
            out.push(format!("cover ({} bytes)", f.bytes.len()));
        }
        out
    }

    /// Puts everything into the edit with the field names of this form.
    fn put(&self, form: &Form, e: &mut Edit) -> Result<()> {
        for t in &self.bodies {
            e.named(t.short_name(), field_of(form, t)?, t.value.clone());
        }
        for (name, raw, value) in &self.flags {
            let ns = block_of(form, &format!("[{raw}]")).ok_or_else(|| bad_args(format!("The template of this page has no setting «{name}»")))?;
            e.named(*name, format!("{ns}[{raw}]"), value.clone());
        }
        if let Some(file) = &self.cover {
            let ns = block_of(form, "[image][file]").ok_or_else(|| bad_args("The template of this page has no cover"))?;
            e.names.push((format!("{ns}[image][file]"), "cover".into()));
            e.files.push((format!("{ns}[image][file]"), file.clone()));
        }
        Ok(())
    }
}

/// The path of the stored cover, after a save.
fn cover_of(form: &Form) -> Option<String> {
    let ns = block_of(form, "[image][file]")?;
    Some(images::stored(form, &format!("{ns}[image]"))).filter(|v| !v.is_empty())
}

async fn page_create(c: &Ctx, a: &Args) -> Result<Value> {
    create(c, a, a.str("parent").unwrap_or(HOME), false).await
}

async fn category_create(c: &Ctx, a: &Args) -> Result<Value> {
    create(c, a, a.need("parent")?, true).await
}

async fn create(c: &Ctx, a: &Args, parent: &str, category: bool) -> Result<Value> {
    let parent: Page = c.admin().page_by(parent).await?;
    let pid = parent.id.as_str();
    let kind = kinds::find("pages")?;
    let t = c.admin().target(kind, NEW, Some(pid)).await?;
    let page = c.admin().page(t.path()).await?;
    let mut form = Form::parse(&page)?;
    let list = template_options(&page);
    let template = choose(&list, a.str("template"), category)?;

    let title = a.need("title")?;
    let all = texts::top_and_blocks(a);
    let extra = Extra::read(c, a, &all).await?;
    let mut e = Edit::default();
    e.named("parent", "names[parent]", pid).named("template", TEMPLATE, template.id.clone());
    all.iter().filter(|t| !t.is_body()).for_each(|t| t.put(&mut e, "names"));
    if let Some(v) = a.bool("inMenu") {
        e.named("inMenu", "names[inmenu]", v);
    }
    let slug = texts::address(c, &mut e, "names[name]", PAGE_ADDRESS, a.str("slug").unwrap_or(title), "0", pid).await?;

    if a.dry() {
        let mut out = plan(&mut form, &e)?.preview(&e);
        out["create"] = json!(if category { "category" } else { "page" });
        out["template"] = template.to_json();
        out["url"] = json!(format!("{}/{slug}/", c.store().http.base()));
        if !extra.is_empty() {
            out["thenWrites"] = json!(extra.names());
        }
        texts::warn_lost(c, &all, &mut out).await?;
        return Ok(out);
    }

    let made = c.admin().create(kind, Some(pid), &e, false).await?;
    let id = made["id"].as_str().unwrap_or("").to_string();
    let mut out = json!({ "created": true, "id": id, "parent": pid, "template": template.to_json() });
    // The page exists from here on: a failure of the second step must keep its id.
    let second = async {
        let (t, form) = open(c, &id, Some(pid)).await?;
        if extra.is_empty() {
            return Ok::<_, crate::error::Error>(form);
        }
        let mut e = Edit::default();
        extra.put(&form, &mut e)?;
        Ok(c.admin().apply(&t, form, &e, false).await?.1)
    }
    .await;
    match second {
        Ok(form) => {
            let stored = form.get("names[name][slug]").unwrap_or("").to_string();
            if extra.cover.is_some() {
                out["cover"] = json!(cover_of(&form));
            }
            out["slug"] = json!(stored);
            merge(&mut out, texts::storefront(c, &stored).await);
        }
        Err(e) => {
            out["partialFailure"] = e.to_json();
            out["next"] = json!(format!(
                "The page exists. Finish it with horoshop_admin_category_update or delete it: horoshop_admin_record_delete entity=pages ids=[{id}]"
            ));
        }
    }
    texts::warn_lost(c, &all, &mut out).await?;
    Ok(out)
}

fn merge(out: &mut Value, more: Value) {
    if let (Some(o), Value::Object(m)) = (out.as_object_mut(), more) {
        o.extend(m);
    }
}

async fn category_update(c: &Ctx, a: &Args) -> Result<Value> {
    let a = &texts::payload(a, "horoshop_admin_category_update")?;
    let id = id_of(c, a.need("id")?).await?;
    let parent = match a.str("parent") {
        Some(p) => Some(c.admin().page_by(p).await?.id),
        None => None,
    };
    let all = texts::top_and_blocks(a);
    let extra = Extra::read(c, a, &all).await?;
    let (t, form) = open(c, &id, parent.as_deref()).await?;
    let mut e = Edit { allow_placeholder_loss: a.flag("allowPlaceholderLoss"), ..Edit::default() };
    all.iter().filter(|t| !t.is_body()).for_each(|t| t.put(&mut e, "names"));
    extra.put(&form, &mut e)?;
    if let Some(v) = a.bool("inMenu") {
        e.named("inMenu", "names[inmenu]", v);
    }
    let mut spliced = Vec::new();
    for (key, after) in [("append", true), ("prepend", false)] {
        let Some(block) = a.obj(key) else { continue };
        for text in texts::top_and_blocks(&block) {
            let field = field_of(&form, &text)?;
            e.names.push((field.clone(), text.short_name()));
            let list = if after { &mut e.append } else { &mut e.prepend };
            list.push((field, text.value.clone()));
            spliced.push(text);
        }
    }
    if let Some(wanted) = a.str("slug") {
        let parent = match &parent {
            Some(p) => p.clone(),
            None => c.admin().page_by(&id).await?.parent,
        };
        texts::address(c, &mut e, "names[name]", PAGE_ADDRESS, wanted, &id, &parent).await?;
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change"));
    }
    let before = cover_of(&form);
    let (mut out, after) = c.admin().apply(&t, form, &e, a.dry()).await?;
    out["id"] = json!(id);
    if !a.dry() {
        if extra.cover.is_some() {
            let now = cover_of(&after);
            out["cover"] = json!({ "was": before, "now": now, "changed": now.is_some() && now != before });
        }
        if a.flag("verbose") {
            out["now"] = texts::full_values(&after, &e);
        }
        if a.has("slug") {
            merge(&mut out, texts::storefront(c, after.get("names[name][slug]").unwrap_or("")).await);
        }
    }
    texts::warn_lost(c, &[all, spliced].concat(), &mut out).await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<select class='select' onchange='f(this, {"a":">"})' name="names[handler]"><option value='0'>[оберіть]</option><option value='add_new_value'>+</option>
        <optgroup label="КАТАЛОГ"><option value='453'>Дім</option><option value='381'>КАТАЛОГ: Товар</option></optgroup>
        <optgroup label="без групи"><option value='172'>Новини</option><option value='201'>Текстова сторінка</option></optgroup></select>"#;

    #[test]
    fn the_template_is_chosen_by_label_and_group() {
        let list = template_options(PAGE);
        assert_eq!(list.len(), 4);
        assert_eq!(choose(&list, None, true).unwrap().id, "381");
        assert_eq!(choose(&list, None, false).unwrap().id, "201");
        assert_eq!(choose(&list, Some("дім"), true).unwrap().id, "453");
        assert!(choose(&list, Some("9"), true).unwrap_err_hint().contains("Новини (172)"));
        let other: Vec<Template> = vec![Template { group: "CATALOG".into(), id: "5".into(), label: "Home".into() }];
        assert_eq!(choose(&other, None, true).unwrap().id, "5");
    }

    trait Hint {
        fn unwrap_err_hint(self) -> String;
    }

    impl Hint for Result<&Template> {
        fn unwrap_err_hint(self) -> String {
            self.err().and_then(|e| e.hint).unwrap_or_default()
        }
    }

    #[test]
    fn the_body_of_a_page_and_of_a_category() {
        let form = Form::fragment(
            r#"<textarea name="extra[i18n][3][text]"></textarea><textarea name="extra_parent[i18n][3][seo_text]"></textarea><input name="extra_parent[show_nav]">"#,
        );
        assert_eq!(body_field(&form, 3, "text").unwrap(), "extra[i18n][3][text]");
        assert_eq!(body_field(&form, 3, "seo_text").unwrap(), "extra_parent[i18n][3][seo_text]");
        assert_eq!(body_field(&form, 1, "text"), None);
        assert_eq!(block_of(&form, "[show_nav]"), Some("extra_parent"));
    }
}
