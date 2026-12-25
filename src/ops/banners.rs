//! Banners of the store.

use super::{Ctx, Op, images, texts};
use crate::admin::edit::plan;
use crate::admin::kinds;
use crate::admin::{Edit, NEW, Val};
use crate::error::{Kind, Result, bad_args, rejected};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use serde_json::{Value, json};

const GROUP: &str = "content";
const SECTIONS: &[&str] = &["banner_line_1", "banner_line_2", "banner_line_3", "top", "banner_line_top", "banner_line_bottom"];
const TEMPLATES: &[&str] = &[
    "image", "image_2x", "image_3x", "image_big", "image_column", "image_cover", "image_small", "image_wide", "image_wide2x", "image_wide3x",
    "image_wideblock", "product", "product_big", "product_column", "product_cover", "product_small", "product_wide",
];
const HOME: &str = "1";
/// The parts of the design that every page shows.
const COMMON: [&str; 4] = ["homepage", "common", "header", "footer"];

pub const OPS: &[Op] = &[op!(Write "horoshop_admin_banner_create", "Add a banner",
    "Creates a banner with a picture in a place of the design. Refuses a place that no page shows. enabled:false keeps it hidden from buyers.",
    "банер додати рекламний слайд баннер добавить акция на главной",
    [
        req("section", T::Enum(SECTIONS), "Place in the design"), req("template", T::Enum(TEMPLATES), "Size and form"),
        req("title", T::Str, "Name in the panel"),
        opt("path", T::Str, "Absolute path of the picture"), opt("url", T::Str, "Or an https address of it"), opt("base64", T::Str, "Or its bytes"),
        opt("page", T::Id, "Page id or path. Default 1 (home). Empty: all pages"), opt("lang", T::Int, "Language id of the picture. Default: the main one"),
        opt("alt", T::Str, "Text of the picture"), opt("imageTitle", T::Str, "Hint over the picture"), opt("borderColor", T::Str, "#rrggbb"), opt("link", T::Str, "Where a click goes"),
        opt("enabled", T::Bool, "Default true"), opt("allowInvisibleSection", T::Bool, "true: also a place that no page shows"),
        opt("filename", T::Str, ""), opt("contentType", T::Str, ""), DRY,
    ],
    create)];

fn has_block(v: &Value, path: &str) -> bool {
    match v {
        Value::Object(m) => m.get("path").and_then(Value::as_str) == Some(path) || m.values().any(|v| has_block(v, path)),
        Value::Array(l) => l.iter().any(|v| has_block(v, path)),
        _ => false,
    }
}

/// True when a page layout places the section and the section is on.
fn visible(design: &Value, section: &str, page: &str) -> bool {
    if design["banners"][section]["enabled"] == json!(false) {
        return false;
    }
    let path = format!("banners.{section}");
    match page {
        HOME => COMMON.iter().any(|part| has_block(&design[*part], &path)),
        _ => has_block(design, &path),
    }
}

/// `banner_line_1 (image), banner_line_2 (image_2x)`: the places of this design and their pictures.
fn places(design: &Value) -> Option<String> {
    let form = |b: &Value| b["skin"].as_str().filter(|s| *s != "block").map_or("image".to_string(), |s| format!("image_{s}"));
    let all: Vec<String> = design["banners"].as_object()?.iter().map(|(name, b)| format!("{name} ({})", form(b))).collect();
    (!all.is_empty()).then(|| format!("This design has: {}", all.join(", ")))
}

/// The picture size of the template, and the proof that the pair exists.
async fn spec(c: &Ctx, template: &str, section: &str) -> Result<Value> {
    let path = format!("/_widget/horoshop_banners_widget/loadSettings/?template={template}&section={section}&page=1");
    let missing = || bad_args(format!("The place «{section}» has no picture template «{template}»"));
    let text = match c.admin().page(&path).await {
        Ok(t) => t,
        Err(e) if e.message.contains("HTTP 400") => return Err(missing()),
        Err(e) => return Err(e),
    };
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let image = &body["response"]["settings"]["data"]["image"];
    if image.is_null() {
        return Err(missing());
    }
    Ok(json!({ "width": image["width"], "height": image["height"] }))
}

fn settings(a: &Args, e: &mut Edit, lang: i64) {
    for (param, field) in [("alt", "image_alt"), ("imageTitle", "image_title")] {
        if let Some(v) = a.str(param) {
            e.named(param, format!("settings[{lang}][{field}]"), v);
        }
    }
    if let Some(v) = a.str("borderColor") {
        e.named("borderColor", "settings[0][border_color]", v);
    }
    if let Some(v) = a.str("link") {
        e.named("link.page", format!("settings[{lang}][link][page]"), "0");
        e.named("link", format!("settings[{lang}][link][value]"), v);
    }
}

/// The stored banner, with its picture, from the list of the new panel.
async fn read_back(c: &Ctx, id: &str) -> Result<Value> {
    let text = c.admin().page("/core-api/admin/banners?perPage=200").await?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let item = body["payload"]["items"].as_array().and_then(|l| l.iter().find(|b| crate::schema::text_of(&b["id"]) == id));
    Ok(item.map_or(Value::Null, tidy))
}

fn tidy(b: &Value) -> Value {
    let texts: Vec<Value> = b["localizable"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            let s: Value = l["settings"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| l["settings"].clone());
            json!({ "lang": l["iso"], "title": l["title"], "image": s["image"], "link": s["link"]["value"], "alt": s["image_alt"] })
        })
        .collect();
    let pages: Vec<&Value> = b["pages"].as_array().into_iter().flatten().map(|p| &p["id"]).collect();
    json!({ "section": b["section"], "template": b["template"], "enabled": b["enabled"], "pages": pages, "texts": texts })
}

async fn create(c: &Ctx, a: &Args) -> Result<Value> {
    let (section, template, title) = (a.need("section")?, a.need("template")?, a.need("title")?);
    let page = match a.str("page") {
        None => HOME.to_string(),
        Some("") => String::new(),
        Some(p) => c.admin().page_by(p).await?.id,
    };
    let file = images::load(c, a, "banner", false).await?;
    let (spec, design, langs) = tokio::join!(spec(c, template, section), async { c.admin().design().await.ok() }, c.admin().languages());
    let spec = spec.map_err(|e| match design.as_ref().and_then(places) {
        Some(p) if e.kind == Kind::BadArgs => e.hint(p),
        _ => e,
    })?;
    let langs = langs?;
    let shown = design.as_ref().map(|d| visible(d, section, &page));
    if shown == Some(false) && !a.flag("allowInvisibleSection") {
        return Err(bad_args(format!("No page shows the place «{section}», buyers would not see the banner"))
            .hint("Take another section, or pass allowInvisibleSection:true"));
    }
    let lang = a.int("lang").or_else(|| langs.iter().find(|l| l.main).map(|l| i64::from(l.id))).unwrap_or(3);

    let mut e = Edit { allow_new: true, ..Edit::default() };
    e.named("section", "names[section]", section).named("template", "names[template]", template);
    e.named("title", format!("names[i18n][{lang}][title]"), title);
    e.named("enabled", "names[enabled]", a.bool("enabled").unwrap_or(true));
    if !page.is_empty() {
        e.named("page", "names[page][]", Val::Many(vec![page.clone()]));
    }
    settings(a, &mut e, lang);
    // The store shows these settings only in the list of the new panel.
    e.blind = e.set.iter().map(|(n, _)| n.clone()).filter(|n| n.starts_with("settings[")).collect();
    let input = format!("settings[{lang}][image]");
    e.names.push((input.clone(), "picture".into()));
    let about = images::about_file(&file);
    e.files.push((input, file));

    let kind = kinds::find("banners")?;
    let mut out = if a.dry() {
        let t = c.admin().target(kind, NEW, None).await?;
        let mut form = c.admin().form(&t).await?;
        let mut out = plan(&mut form, &e)?.preview(&e);
        out["create"] = json!("banner");
        out
    } else {
        c.admin().create(kind, None, &e, false).await?
    };
    out["pictureSize"] = json!({ "wanted": spec, "given": about });
    if shown.is_none() {
        out["note"] = json!("The design of the store is not readable, so the place was not checked");
    }
    if !a.dry() {
        let id = out["id"].as_str().unwrap_or("").to_string();
        let now = read_back(c, &id).await?;
        let has_picture = now["texts"].as_array().is_some_and(|l| l.iter().any(|t| !t["image"].is_null()));
        if !now.is_null() && !has_picture {
            return Err(rejected(format!("The banner {id} exists but has no picture"))
                .hint(format!("Delete it: horoshop_admin_record_delete entity=banners ids=[{id}]")));
        }
        out["banner"] = now;
        if let Some(o) = out.as_object_mut() {
            o.remove("notVisible");
        }
    }
    texts::warn_lost(c, &[], &mut out).await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_place_gets_the_places_of_the_design() {
        let design = json!({"banners":{"banner_line_1":{"skin":"block"},"banner_line_2":{"skin":"2x"},"promo":{}}});
        assert_eq!(places(&design).unwrap(), "This design has: banner_line_1 (image), banner_line_2 (image_2x), promo (image)");
        assert_eq!((places(&json!({})), places(&json!({"banners":{}}))), (None, None));
    }

    #[test]
    fn a_place_is_visible_when_a_layout_has_it() {
        let d = json!({"banners":{"top":{"enabled":false}},"homepage":{"sections":{"main":{"blocks":[{"path":"banners.banner_line_1"},{"path":"banners.top"}]}}},
            "catalog":{"sections":[{"blocks":[{"path":"banners.banner_line_2"}]}]}});
        assert!(visible(&d, "banner_line_1", "1"));
        assert!(!visible(&d, "banner_line_2", "1") && visible(&d, "banner_line_2", "97"));
        assert!(!visible(&d, "top", "1"));
    }

    #[test]
    fn the_stored_banner_is_short() {
        let b = json!({"section":"s","template":"image","enabled":false,"pages":[{"id":1,"title":"Home"}],
            "localizable":[{"iso":"uk","title":"T","settings":"{\"image\":\"/a.png\",\"link\":{\"value\":\"/x/\"}}"}]});
        let t = tidy(&b);
        assert_eq!(t["texts"][0]["image"], "/a.png");
        assert_eq!(t["texts"][0]["link"], "/x/");
        assert_eq!(t["pages"][0], 1);
    }
}
