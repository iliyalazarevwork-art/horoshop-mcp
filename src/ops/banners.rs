//! The banners of a store and the places of the design where they stand.

use super::overlay::{element_out, elements};
use super::{Ctx, Op, images, overlay};
use crate::admin::banners::{Banner, Side};
use crate::error::{Error, Kind, Result, bad_args, not_found};
use crate::op;
use crate::schema::{Args, DRY, Param, T, join, lang_index, lang_name, opt, req, text_of};
use serde_json::{Map, Value, json};

const GROUP: &str = "content";
const HOME: &str = "1";
const RIBBON: &str = "ribbon";
/// A banner with products of the store: one form for every place, and only the panel fills it.
const PRODUCT: &str = "product";
/// The second and the third picture of the place with a big one.
const SMALL: &str = "image_small";
/// Width and height in px.
pub(super) type Size = (u32, u32);

/// What a banner can have. The same for a new one and for a change.
const LOOK: [Param; 22] = [
    opt("path", T::Str, "Absolute path of the picture"),
    opt("url", T::Str, "Or an https address of it"),
    opt("base64", T::Str, "Or its bytes"),
    opt("filename", T::Str, ""),
    opt("contentType", T::Str, ""),
    opt("page", T::Many(&T::Id), "Pages that show it: ids or paths. A new banner: default 1, the home page"),
    opt("link", T::Str, "Where a click goes: /sale/, https://… or a page id"),
    opt("alt", T::Str, "Text of the picture for search engines"),
    opt("imageTitle", T::Str, "Hint over the picture"),
    opt("borderColor", T::Str, "#rrggbb"),
    opt("background", T::Str, "#rrggbb. Behind the picture or instead of it"),
    opt("elements", T::List(&T::Obj(overlay::PARAMS)), "Texts and buttons over the picture: the whole new list, up to 12"),
    opt("text", T::Str, "Only section top: the line over the header"),
    opt("textColor", T::Str, "Only top"),
    opt("height", T::Enum(&["s", "m", "l"]), "Only top"),
    opt("device", T::Enum(&["any", "desktop", "mobile"]), "Only top: who sees it"),
    opt("closeButton", T::Bool, "Only top: a buyer can close it"),
    opt("lang", T::Id, "ua, ru, en… Default: every language of the store"),
    opt("enabled", T::Bool, "false: buyers do not see it"),
    opt("position", T::Int, "1 = the first in its place. A new banner: default the last"),
    opt("allowInvisibleSection", T::Bool, "true: also when no page shows it"),
    DRY,
];
const NEW: [Param; 25] = join(
    [
        req("section", T::Str, "Place from horoshop_admin_banners: banner_line_1, top, banner_line_top…"),
        req("title", T::Str, "Name in the panel"),
        opt("template", T::Str, "Not needed: the place decides the form"),
    ],
    LOOK,
);
const CHANGE: [Param; 25] =
    join([req("id", T::Int, "Banner id"), opt("section", T::Str, "Move it to another place"), opt("title", T::Str, "Name in the panel")], LOOK);

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_banners", "Read the banners",
        "The places for banners of this design in the order of the page, the picture size of each place, and the banners in it: pages, picture, link, texts. notVisible says why buyers do not see a banner. Delete one with horoshop_admin_record_delete entity=banners.",
        "банери список слайдер баннеры рекламні слайди карусель какие баннеры",
        [opt("section", T::Str, "Only this place")], list),
    op!(Write "horoshop_admin_banner_create", "Add a banner",
        "Puts a picture, or only a colour with texts and buttons, in a place of the design. section top is a line of text over the header. Refuses a place that no page shows. Without a picture file: background and elements.",
        "банер додати рекламний слайд баннер добавить акция на главной смужка над шапкою полоса",
        NEW, create),
    op!(Write "horoshop_admin_banner_update", "Change a banner",
        "Changes only what you name: the picture, the link, the texts over it, the pages, the place, the order (position). enabled:false hides it.",
        "банер змінити замінити картинку посилання порядок сховати вимкнути баннер изменить заменить скрыть выключить включить ссылка слайд",
        CHANGE, update),
];

/// Width of a picture and its heights by the size of the place: s, m, l.
const SIZES: [(&str, u32, [u32; 3]); 10] = [
    ("wideblock", 1920, [288, 576, 768]),
    ("cover", 1920, [400, 600, 800]),
    ("block", 1440, [216, 432, 576]),
    ("wide2x", 960, [288, 576, 864]),
    ("2x", 720, [216, 432, 648]),
    ("wide3x", 640, [320, 640, 800]),
    ("3x", 480, [240, 480, 720]),
    ("wide4x", 480, [240, 480, 720]),
    ("4x", 360, [180, 360, 540]),
    (RIBBON, 1920, [30, 40, 50]),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Home,
    /// The line over the header.
    Top,
    /// Over or under the content of the pages that a banner names.
    Inner,
}

/// A place of the design for banners.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Place {
    pub section: String,
    spot: Spot,
    /// `block`, `2x`, `cover`…
    form: String,
    size: String,
    on: bool,
    computer: bool,
    phone: bool,
}

impl Place {
    /// The form of a banner here, by its number in the place. One kind of place has a big picture and two small ones.
    pub fn template(&self, nth: usize) -> String {
        match (self.form.as_str(), nth) {
            (RIBBON, _) => RIBBON.into(),
            ("block", _) => "image".into(),
            ("blockplus", 1 | 2) => SMALL.into(),
            ("blockplus", _) => "image_big".into(),
            (form, _) => format!("image_{form}"),
        }
    }

    /// The form that a banner takes here. A banner in a form of another place is not on the site.
    pub fn form_of(&self, b: &Banner, nth: usize) -> String {
        let fits = b.template == PRODUCT || [0, 1].iter().any(|n| self.template(*n) == b.template);
        if fits { b.template.clone() } else { self.template(nth) }
    }

    fn dimensions(&self, template: &str) -> Size {
        let (width, heights) = match (self.form.as_str(), template) {
            ("blockplus", SMALL) => (480, [216; 3]),
            ("blockplus", _) => (960, [432; 3]),
            (form, _) => SIZES.iter().find(|(n, ..)| *n == form).map_or((1440, [216, 432, 576]), |(_, w, h)| (*w, *h)),
        };
        (width, heights[["s", "m", "l"].iter().position(|s| *s == self.size).unwrap_or(1)])
    }

    /// `1440x576`: the size of a picture for this place, by the number of the banner in it.
    pub fn picture(&self, nth: usize) -> String {
        let (width, height) = self.dimensions(&self.template(nth));
        format!("{width}x{height}")
    }

    pub fn on_home(&self) -> bool {
        self.spot == Spot::Home && self.on && (self.computer || self.phone)
    }

    pub fn describe(&self) -> Value {
        let place = match (self.spot, self.computer, self.phone) {
            (Spot::Top, ..) => "a line of text over the header of every page",
            (Spot::Inner, ..) if self.section.ends_with("top") => "over the content of the pages that a banner names, not the home page",
            (Spot::Inner, ..) => "under the content of the pages that a banner names, not the home page",
            (_, true, true) => "home page",
            (_, true, false) => "home page, only computers",
            (_, false, true) => "home page, only phones",
            _ => "no page of the design has it",
        };
        let mut v = json!({ "section": self.section, "where": place });
        match self.spot {
            Spot::Top => {}
            _ if self.form == "blockplus" => v["picture"] = json!(format!("{} the first, {} the second and the third", self.picture(0), self.picture(1))),
            _ => v["picture"] = json!(self.picture(0)),
        }
        if self.spot == Spot::Home {
            v["form"] = json!(self.form);
        }
        if !self.on {
            v["on"] = json!(false);
        }
        v
    }

    /// Why buyers do not see a banner here with these pages.
    fn hides(&self, pages: &[String]) -> Option<String> {
        let home = pages.iter().any(|p| p == HOME);
        let section = &self.section;
        match self.spot {
            _ if !self.on => Some(format!("The design has the place «{section}» off")),
            Spot::Home if !self.on_home() => Some(format!("No page of the design has the place «{section}»")),
            Spot::Home if !home => Some(format!("«{section}» is only on the home page: page = 1")),
            Spot::Top if !pages.is_empty() => Some("The store shows this line only when the banner names no page: page = []".into()),
            Spot::Inner if pages.iter().all(|p| p == HOME) => Some(format!("«{section}» needs the pages that show it, and the home page has no such place")),
            _ => None,
        }
    }
}

/// Every `path` of the blocks, in the order of the page.
fn blocks<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Object(m) => {
            out.extend(m.get("path").and_then(Value::as_str));
            m.values().for_each(|v| blocks(v, out));
        }
        Value::Array(l) => l.iter().for_each(|v| blocks(v, out)),
        _ => {}
    }
}

/// The places of the design: the line over the header, the home page from its top to its bottom, other pages.
pub(super) fn places(design: &Value) -> Vec<Place> {
    let (mut computer, mut phone) = (Vec::new(), Vec::new());
    blocks(&design["homepage"], &mut computer);
    blocks(&design["mobile"]["homepage"], &mut phone);
    let place = |section: &str, spot: Spot, v: &Value| {
        let at = |list: &[&str]| list.iter().position(|p| p.strip_prefix("banners.") == Some(section));
        let word = |v: &Value, or: &str| v.as_str().unwrap_or(or).to_string();
        let form = match spot {
            Spot::Top => RIBBON.into(),
            Spot::Inner => "block".into(),
            Spot::Home => word(&v["skin"], "block"),
        };
        let p = Place {
            section: section.into(),
            spot,
            form,
            size: word(&v["props"]["size"], "m"),
            on: v["enabled"] != json!(false),
            computer: at(&computer).is_some(),
            phone: at(&phone).is_some(),
        };
        (at(&computer).or(at(&phone)).unwrap_or(usize::MAX), p)
    };
    let mut home: Vec<_> = design["banners"].as_object().into_iter().flatten().map(|(n, v)| place(n, Spot::Home, v)).collect();
    home.sort_by_key(|(at, _)| *at);
    let one = |section: &str, spot: Spot, v: &Value| v.is_object().then(|| place(section, spot, v));
    let inner = |section: &str| one(section, Spot::Inner, &design["catalog"]["banners"][section]);
    let all = one("top", Spot::Top, &design["common"]["banners"]["top"]).into_iter().chain(home);
    all.chain(inner("banner_line_top")).chain(inner("banner_line_bottom")).map(|(_, p)| p).collect()
}

fn find<'a>(places: &'a [Place], section: &str) -> Result<&'a Place> {
    places.iter().find(|p| p.section.eq_ignore_ascii_case(section.trim())).ok_or_else(|| {
        let all: Vec<String> = places.iter().map(|p| p.section.clone()).collect();
        bad_args(format!("This design has no place «{section}»")).hint(format!("It has: {}. horoshop_admin_banners says where they are", all.join(", ")))
    })
}

/// The name of a parameter and the field of the store.
const OF_PICTURE: &[(&str, &str)] = &[("alt", "image_alt"), ("imageTitle", "image_title"), ("borderColor", "border_color"), ("background", "background_color")];
const OF_LINE: &[(&str, &str)] = &[
    ("text", "text"),
    ("background", "bg_color"),
    ("textColor", "text_color"),
    ("height", "height"),
    ("device", "version"),
    ("closeButton", "display_close_button"),
    ("borderColor", "border_color"),
];
fn fields(template: &str) -> &'static [(&'static str, &'static str)] {
    if template == RIBBON { OF_LINE } else { OF_PICTURE }
}

/// `/sale/`, `https://…`, `tel:…`, or the id of a page.
pub(super) fn link_in(link: &str) -> Result<Value> {
    let l = link.trim();
    if !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()) {
        return Ok(json!({ "page": l, "value": "" }));
    }
    let good = l.is_empty() || l.starts_with(['/', '#']) || ["https://", "http://", "mailto:", "tel:", "viber:", "tg:"].iter().any(|s| l.starts_with(s));
    if good { Ok(json!({ "page": "0", "value": l })) } else { Err(bad_args(format!("The link «{l}» must start with / or https://"))) }
}

pub(super) fn link_out(link: &Value) -> String {
    match text_of(&link["page"]).as_str() {
        "" | "0" => text_of(&link["value"]),
        page => page.into(),
    }
}

/// What a banner says in one language, in the words of a call. What the store fills by itself is not here.
fn said(template: &str, s: &Side) -> Map<String, Value> {
    let v = s.values();
    let of = |field: &str| v.get(field).cloned().unwrap_or(Value::Null);
    let mut all = vec![("title", json!(s.title)), ("image", of("image")), ("link", json!(link_out(&of("link"))))];
    all.extend(fields(template).iter().map(|(param, field)| match *param {
        "closeButton" => (*param, if matches!(text_of(&of(field)).as_str(), "" | "0") { Value::Null } else { json!(true) }),
        param => (param, of(field)),
    }));
    let over: Vec<Value> = of("elements").as_array().into_iter().flatten().map(element_out).collect();
    all.push(("elements", if over.is_empty() { Value::Null } else { json!(over) }));
    all.into_iter().filter(|(_, v)| !v.is_null() && *v != "" && *v != "none").map(|(k, v)| (k.to_string(), v)).collect()
}

/// The values that are different, with the name of the value.
fn different<'a>(a: &'a Map<String, Value>, b: &'a Map<String, Value>) -> impl Iterator<Item = (&'a String, Value, Value)> {
    let names = a.keys().chain(b.keys().filter(|k| !a.contains_key(*k)));
    let of = |m: &Map<String, Value>, k: &str| m.get(k).cloned().unwrap_or(Value::Null);
    names.map(move |k| (k, of(a, k), of(b, k))).filter(|(_, x, y)| x != y)
}

fn code(s: &Side) -> &'static str {
    u8::try_from(s.lang).map_or("?", lang_name)
}

/// A banner for an answer. Another language says only what is different from the first one.
fn show(b: &Banner) -> Value {
    let mut out = json!({ "enabled": b.enabled, "pages": b.pages });
    if b.id > 0 {
        out["id"] = json!(b.id);
    }
    let Some(first) = b.sides.first() else { return out };
    let main = said(&b.template, first);
    for s in &b.sides[1..] {
        let other: Map<String, Value> = different(&main, &said(&b.template, s)).map(|(k, _, v)| (k.clone(), v)).collect();
        if !other.is_empty() {
            out[code(s)] = Value::Object(other);
        }
    }
    out.as_object_mut().into_iter().for_each(|o| o.extend(main.clone()));
    out
}

/// The banners of one place, from the first to the last.
fn of_place<'a>(all: &'a [Banner], section: &str) -> impl Iterator<Item = &'a Banner> {
    all.iter().filter(move |b| b.section == section)
}

async fn list(c: &Ctx, a: &Args) -> Result<Value> {
    let (design, all, pages) = tokio::try_join!(c.admin().design(), c.admin().banners(), c.admin().pages())?;
    let places = places(&design);
    let wanted = a.str("section").map(|s| find(&places, s)).transpose()?;
    let with_reason = |p: &Place, b: &Banner| {
        let mut v = show(b);
        if let Some(why) = p.hides(&b.pages).filter(|_| b.enabled) {
            v["notVisible"] = json!(why);
        }
        v
    };
    let rows = places.iter().filter(|p| wanted.is_none_or(|w| w.section == p.section)).map(|p| {
        let mut v = p.describe();
        v["banners"] = of_place(&all, &p.section).map(|b| with_reason(p, b)).collect();
        v
    });
    let mut out = json!({ "places": rows.collect::<Vec<_>>() });
    let lost: Vec<&Banner> = all.iter().filter(|b| !places.iter().any(|p| p.section == b.section)).collect();
    if wanted.is_none() && !lost.is_empty() {
        out["withoutPlace"] = lost
            .iter()
            .map(|b| {
                let mut v = show(b);
                v["section"] = json!(b.section);
                v
            })
            .collect();
    }
    let used = |id: &str| all.iter().any(|b| b.pages.iter().any(|p| p == id));
    out["pageTitles"] = Value::Object(pages.iter().filter(|p| used(&p.id)).map(|p| (p.id.clone(), json!(p.title))).collect());
    Ok(out)
}

/// The ids of the pages that the call names.
async fn pages_of(c: &Ctx, a: &Args) -> Result<Option<Vec<String>>> {
    if !a.has("page") {
        return Ok(None);
    }
    let names = a.strs("page");
    if names.is_empty() {
        return Ok(Some(names));
    }
    let all = c.admin().pages().await?;
    names.iter().map(|n| crate::admin::pages::find(&all, n).map(|p| p.id.clone())).collect::<Result<_>>().map(Some)
}

/// The languages that the call changes.
fn langs_of(a: &Args, sides: &[Side]) -> Result<Vec<i64>> {
    let all: Vec<i64> = sides.iter().map(|s| s.lang).collect();
    let Some(l) = a.str("lang") else { return Ok(all) };
    let id = l.parse().or_else(|_| lang_index(l).map(i64::from))?;
    if all.contains(&id) {
        Ok(vec![id])
    } else {
        let on: Vec<&str> = sides.iter().map(code).collect();
        Err(bad_args(format!("The language «{l}» is off in this store")).hint(format!("On: {}", on.join(", "))))
    }
}

/// Puts the arguments of a call into a banner.
fn fill(b: &mut Banner, a: &Args, langs: &[i64], place: Size) -> Result<()> {
    let line = b.template == RIBBON;
    if let Some(p) = ["alt", "imageTitle", "borderColor", "background", "elements", "link", "text"].iter().find(|p| b.template == PRODUCT && a.has(p)) {
        return Err(bad_args(format!("This banner shows products, it has no «{p}» here"))
            .hint("Only the panel fills such a banner. Its title, pages, place, position and enabled can change here"));
    }
    let foreign = if line { ["alt", "imageTitle", "elements"].as_slice() } else { &["text", "textColor", "height", "device", "closeButton"] };
    if let Some(p) = foreign.iter().find(|p| a.has(p)) {
        let hint = if line { "It has text, background, textColor, link" } else { "A text over a picture goes to elements" };
        return Err(bad_args(if line {
            format!("The line over the header has no «{p}»")
        } else {
            format!("«{p}» is only for the line over the header, section top")
        })
        .hint(hint));
    }
    b.enabled = a.bool("enabled").unwrap_or(b.enabled);
    for s in &mut b.sides {
        let own = langs.contains(&s.lang);
        let mut v = s.values();
        if let Some(list) = a.get("elements").and_then(Value::as_array) {
            let old = v.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
            v.insert("elements".into(), json!(elements(list, &old, own, place)?));
        }
        if own {
            if let Some(t) = a.str("title") {
                s.title = t.into();
            }
            if let Some(l) = a.str("link") {
                v.insert("link".into(), link_in(l)?);
            }
            for (param, field) in fields(&b.template) {
                if let Some(x) = a.get(param) {
                    v.insert((*field).into(), json!(text_of(x)));
                }
            }
        }
        s.set(v);
    }
    Ok(())
}

/// The picture of the call, when it has one.
async fn picture(c: &Ctx, a: &Args) -> Result<Option<crate::net::File>> {
    if ["path", "url", "base64"].iter().any(|k| a.has(k)) { images::load(c, a, "banner", false).await.map(Some) } else { Ok(None) }
}

/// What a person must know about the look before the banner is on the site.
fn advice(b: &Banner, place: Size, file: Option<&crate::net::File>) -> Vec<String> {
    let mut out = Vec::new();
    let (width, height) = place;
    if let Some((w, h)) = file.and_then(|f| images::size(&f.bytes)) {
        let ratio = (f64::from(w) / f64::from(h)) / (f64::from(width) / f64::from(height));
        if !(0.97..=1.03).contains(&ratio) {
            out.push(format!("The picture is {w}x{h}, the place is {width}x{height}: the store cuts the edges off"));
        }
        if w < width {
            out.push(format!("The picture is {w} px wide, the place is {width}: it will not be sharp"));
        }
    }
    let values = b.sides.first().map(Side::values).unwrap_or_default();
    out.extend(overlay::advice(values.get("elements").and_then(Value::as_array).map_or(&[], Vec::as_slice), place));
    out
}

/// Moves a banner in its place and saves the order.
async fn put_at(c: &Ctx, all: &[Banner], b: &Banner, position: i64) -> Result<()> {
    let mut ids: Vec<i64> = of_place(all, &b.section).map(|x| x.id).filter(|id| *id != b.id).collect();
    ids.insert(usize::try_from(position - 1).unwrap_or(0).min(ids.len()), b.id);
    c.admin().banners_sort(&ids).await
}

/// Saves a banner, puts it at its position and reads it again. A new picture gets its address only in the store.
async fn save(c: &Ctx, b: &Banner, file: Option<&crate::net::File>, langs: &[i64], position: Option<i64>, out: &mut Value) -> Result<()> {
    let id = c.admin().banner_save(b, file.map(|f| (langs, f))).await?;
    out["id"] = json!(id);
    let mut all = c.admin().banners().await?;
    if let Some(at) = position {
        put_at(c, &all, &Banner { id, ..b.clone() }, at).await?;
        all = c.admin().banners().await?;
    }
    let now = all.iter().find(|x| x.id == id).ok_or_else(|| Error::new(Kind::NotSaved, format!("The store took the banner {id} and does not show it")))?;
    let mut lost: Vec<String> = Vec::new();
    for s in &b.sides {
        let have = now.sides.iter().find(|x| x.lang == s.lang).map(|x| said(&now.template, x)).unwrap_or_default();
        let fresh = file.is_some() && langs.contains(&s.lang);
        if fresh && !have.contains_key("image") {
            lost.push(format!("picture ({})", code(s)));
        }
        lost.extend(different(&said(&b.template, s), &have).filter(|(k, ..)| !(fresh && *k == "image")).map(|(k, ..)| format!("{k} ({})", code(s))));
    }
    let same = (now.enabled, &now.section, &now.pages) == (b.enabled, &b.section, &b.pages);
    if !lost.is_empty() || !same {
        let what = if lost.is_empty() { "on, place or pages".into() } else { lost.join(", ") };
        return Err(Error::new(Kind::NotSaved, format!("The banner {id} is there, but the store did not keep: {what}")).details(show(now)));
    }
    out["saved"] = json!(true);
    out["banner"] = show(now);
    out["position"] = json!(of_place(&all, &b.section).position(|x| x.id == id).map(|n| n + 1));
    Ok(())
}

async fn create(c: &Ctx, a: &Args) -> Result<Value> {
    let (design, all, langs, pages, file) = tokio::try_join!(c.admin().design(), c.admin().banners(), c.admin().languages(), pages_of(c, a), picture(c, a))?;
    let places = places(&design);
    let place = find(&places, a.need("section")?)?;
    let template = place.template(of_place(&all, &place.section).filter(|b| b.enabled).count());
    if let Some(other) = a.str("template").filter(|t| *t != template) {
        return Err(bad_args(format!("The place «{}» takes the form {template}, not {other}", place.section)).hint("Leave template out"));
    }
    let pages = pages.unwrap_or_else(|| if place.spot == Spot::Home { vec![HOME.into()] } else { Vec::new() });
    if let Some(why) = place.hides(&pages).filter(|_| !a.flag("allowInvisibleSection")) {
        return Err(bad_args(format!("{why}. Buyers would not see the banner"))
            .hint("horoshop_admin_banners shows the places. allowInvisibleSection:true makes it anyway"));
    }
    let size = place.dimensions(&template);
    let settings = match template.as_str() {
        RIBBON => json!({ "height": "s", "image": "", "text": "", "link": { "page": "0", "value": "" }, "bg_color": "#000", "text_color": "#fff",
            "version": "any", "display_close_button": "0", "border_color": "none" }),
        _ => json!({ "border_color": "none", "link": { "page": "0", "value": "" }, "image_alt": "", "image_title": "" }),
    };
    let side = |l: &crate::admin::lang::Lang| Side { lang: l.id.into(), iso: l.code.into(), title: String::new(), settings: settings.to_string() };
    let mut sides: Vec<&crate::admin::lang::Lang> = langs.iter().filter(|l| l.editable).collect();
    sides.sort_by_key(|l| !l.main);
    let mut b = Banner {
        id: 0,
        section: place.section.clone(),
        template,
        enabled: true,
        pages,
        sides: sides.into_iter().map(side).collect(),
        rank: of_place(&all, &place.section).count() as i64 + 1,
    };
    let langs = langs_of(a, &b.sides)?;
    fill(&mut b, a, &langs, size)?;
    // A banner without a name in one language has an empty line in the panel.
    let title = a.need("title")?;
    b.sides.iter_mut().filter(|s| s.title.is_empty()).for_each(|s| s.title = title.into());
    let empty = match place.spot {
        Spot::Top => !a.has("text"),
        _ => file.is_none() && !(a.has("background") || a.has("elements")),
    };
    if empty {
        return Err(bad_args(if place.spot == Spot::Top {
            "The line over the header needs text"
        } else {
            "The banner is empty: give a picture (path, url or base64), or background with elements"
        }));
    }
    let mut out = json!({ "place": place.describe(), "banner": show(&b) });
    finish(c, &b, file, &langs, size, a, &mut out).await?;
    Ok(out)
}

/// The last part of both changes: the advice, the plan or the save.
async fn finish(c: &Ctx, b: &Banner, file: Option<crate::net::File>, langs: &[i64], size: Size, a: &Args, out: &mut Value) -> Result<()> {
    if let Some(f) = &file {
        out["picture"] = json!({ "wanted": format!("{}x{}", size.0, size.1), "given": images::about_file(f) });
    }
    let advice = if b.template == RIBBON { Vec::new() } else { advice(b, size, file.as_ref()) };
    if !advice.is_empty() {
        out["advice"] = json!(advice);
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(());
    }
    save(c, b, file.as_ref(), langs, a.int("position"), out).await
}

/// `[{"field": "link", "lang": "ua", "from": …, "to": …}]`
fn changes(old: &Banner, new: &Banner) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |field: &str, from: Value, to: Value| {
        if from != to {
            out.push(json!({ "field": field, "from": from, "to": to }));
        }
    };
    add("enabled", json!(old.enabled), json!(new.enabled));
    add("section", json!(old.section), json!(new.section));
    add("template", json!(old.template), json!(new.template));
    add("page", json!(old.pages), json!(new.pages));
    for (a, b) in old.sides.iter().zip(&new.sides) {
        for (field, from, to) in different(&said(&old.template, a), &said(&new.template, b)) {
            out.push(json!({ "field": field, "lang": code(b), "from": from, "to": to }));
        }
    }
    out
}

async fn update(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.int("id").unwrap_or(0);
    let (design, all, pages, file) = tokio::try_join!(c.admin().design(), c.admin().banners(), pages_of(c, a), picture(c, a))?;
    let places = places(&design);
    let old = all.iter().find(|b| b.id == id).ok_or_else(|| not_found(format!("There is no banner {id}")).hint("horoshop_admin_banners shows the ids"))?;
    let mut b = old.clone();
    if let Some(section) = a.str("section") {
        let place = find(&places, section)?;
        if (place.spot == Spot::Top) != (b.template == RIBBON) {
            return Err(bad_args("A picture cannot become the line over the header, and the line cannot become a picture")
                .hint("Make a new banner and delete this one"));
        }
        b.section = place.section.clone();
    }
    b.pages = pages.unwrap_or(b.pages);
    let langs = langs_of(a, &b.sides)?;
    let place = places.iter().find(|p| p.section == b.section);
    if let Some(p) = place {
        // After a change of the design an old banner can have the form of another place.
        b.template = p.form_of(&b, of_place(&all, &b.section).filter(|x| x.enabled && x.id != id).count());
    }
    let size = place.map_or((1440, 432), |p| p.dimensions(&b.template));
    if file.is_some() && !b.template.starts_with("image") {
        return Err(bad_args("This banner has no picture of its own: only the panel changes the pictures of a product banner"));
    }
    fill(&mut b, a, &langs, size)?;
    let changes = changes(old, &b);
    let mut out = json!({ "id": id, "changes": changes });
    let moved = a.int("position").filter(|at| of_place(&all, &b.section).position(|x| x.id == id).is_none_or(|n| n as i64 + 1 != *at));
    if let Some(at) = moved {
        out["position"] = json!({ "to": at });
    }
    if let Some(why) = place.map_or_else(|| Some(format!("The design has no place «{}»", b.section)), |p| p.hides(&b.pages)).filter(|_| b.enabled) {
        out["notVisible"] = json!(why);
    }
    if changes.is_empty() && file.is_none() && moved.is_none() {
        out["note"] = json!("The banner already has these values");
        return Ok(out);
    }
    finish(c, &b, file, &langs, size, a, &mut out).await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Size = (1440, 432);

    fn design() -> Value {
        json!({
            "common": {"banners": {"top": {"enabled": true, "skin": "ribbon"}}},
            "banners": {"banner_line_1": {"skin": "2x", "props": {"size": "m"}}, "banner_line_2": {"skin": "blockplus"}, "banner_line_3": {"skin": "block", "props": {"size": "l"}},
                "banner_line_4": {"skin": "cover", "enabled": false}, "banner_line_5": {"skin": "4x"}},
            "homepage": {"sections": {"main": {"blocks": [{"path": "banners.banner_line_3"}, {"type": "group", "blocks": [{"path": "banners.banner_line_1"}]},
                {"path": "banners.banner_line_4"}, {"path": "banners.banner_line_5"}]}}},
            "mobile": {"homepage": {"sections": {"main": {"blocks": [{"path": "banners.banner_line_3"}, {"path": "banners.banner_line_1"}]}}}},
            "catalog": {"banners": {"banner_line_top": {"props": {"size": "m"}}}},
        })
    }

    fn side(lang: i64, title: &str, settings: Value) -> Side {
        Side { lang, iso: String::new(), title: title.into(), settings: settings.to_string() }
    }

    fn banner(template: &str, sides: Vec<Side>) -> Banner {
        Banner { id: 5, section: "banner_line_1".into(), template: template.into(), enabled: true, pages: vec!["1".into()], sides, rank: 1 }
    }

    fn args(v: Value) -> Args {
        Args(v.as_object().unwrap().clone())
    }

    #[test]
    fn the_places_go_in_the_order_of_the_page() {
        let all = places(&design());
        let brief: Vec<_> = all.iter().map(|p| (p.section.as_str(), p.template(0), p.picture(0))).collect();
        let want = [
            ("top", "ribbon", "1920x40"),
            ("banner_line_3", "image", "1440x576"),
            ("banner_line_1", "image_2x", "720x432"),
            ("banner_line_4", "image_cover", "1920x600"),
            ("banner_line_5", "image_4x", "360x360"),
            ("banner_line_2", "image_big", "960x432"),
            ("banner_line_top", "image", "1440x432"),
        ];
        assert_eq!(brief, want.map(|(s, t, p)| (s, t.to_string(), p.to_string())));
        assert_eq!((all[5].template(1), all[5].picture(2), all[5].template(3)), (SMALL.to_string(), "480x216".to_string(), "image_big".to_string()));
        assert_eq!(all[4].describe()["where"], "home page, only computers");
        assert!(find(&all, "Banner_Line_1").is_ok() && find(&all, "side").unwrap_err().hint.unwrap().contains("banner_line_5"));
    }

    #[test]
    fn a_banner_that_nobody_would_see_has_a_reason() {
        let all = places(&design());
        let why = |section: &str, pages: &[&str]| find(&all, section).unwrap().hides(&pages.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        assert!(why("banner_line_1", &["1"]).is_none() && why("banner_line_1", &["1", "97"]).is_none());
        assert!(why("banner_line_1", &[]).is_some() && why("banner_line_1", &["97"]).unwrap().contains("page = 1"));
        assert!(why("top", &[]).is_none() && why("top", &["1"]).is_some());
        assert!(why("banner_line_top", &["97"]).is_none() && why("banner_line_top", &["1"]).is_some() && why("banner_line_top", &[]).is_some());
        assert!(why("banner_line_2", &["1"]).unwrap().contains("No page") && why("banner_line_4", &["1"]).unwrap().contains("off"));
    }

    #[test]
    fn another_language_says_only_what_is_different() {
        let picture = |image: &str, link: &str| json!({"image": image, "border_color": "none", "image_alt": "", "link": {"page": "0", "value": link}});
        let b = banner("image", vec![side(3, "Акція", picture("/a.jpg", "/sale/")), side(1, "Акція", picture("", "/ru/sale/"))]);
        let v = show(&b);
        assert_eq!((&v["image"], &v["link"], v.get("alt"), v.get("borderColor")), (&json!("/a.jpg"), &json!("/sale/"), None, None));
        assert_eq!(v["ru"], json!({"image": null, "link": "/ru/sale/"}));
        let text = json!({"text": "Доставка 0 грн", "bg_color": "#111", "version": "any", "display_close_button": "0", "link": {"page": "928", "value": ""}});
        let v = show(&banner(RIBBON, vec![side(3, "", text)]));
        assert_eq!((&v["text"], &v["background"], &v["link"], v.get("closeButton")), (&json!("Доставка 0 грн"), &json!("#111"), &json!("928"), None));
    }

    #[test]
    fn a_change_touches_only_what_the_call_names() {
        let old = banner("image", vec![side(3, "A", json!({"image": "/a.jpg", "x": 1})), side(1, "B", json!({"image": "/b.jpg"}))]);
        let mut new = old.clone();
        fill(&mut new, &args(json!({"link": "/new/", "enabled": false})), &[1], WIDE).unwrap();
        let link = json!({"field": "link", "lang": "ru", "from": null, "to": "/new/"});
        assert_eq!(changes(&old, &new), [json!({"field": "enabled", "from": true, "to": false}), link]);
        assert_eq!(new.sides[0].values(), old.sides[0].values());
        assert_eq!(new.sides[1].values()["image"], "/b.jpg");
        assert!(fill(&mut new, &args(json!({"text": "x"})), &[1], WIDE).unwrap_err().hint.unwrap().contains("elements"));
        assert!(fill(&mut banner(RIBBON, vec![]), &args(json!({"alt": "x"})), &[], (1920, 40)).is_err());
    }

    #[test]
    fn a_banner_takes_the_form_of_its_place() {
        let all = places(&design());
        let form = |section: &str, template: &str, nth: usize| find(&all, section).unwrap().form_of(&banner(template, vec![]), nth);
        assert_eq!(form("banner_line_1", "image", 0), "image_2x");
        assert_eq!((form("banner_line_2", "image", 0), form("banner_line_2", "image", 1)), ("image_big".into(), "image_small".into()));
        assert_eq!(form("banner_line_2", "image_small", 0), "image_small", "a form of this place stays");
        assert_eq!(form("banner_line_1", PRODUCT, 0), PRODUCT);
        let e = fill(&mut banner(PRODUCT, vec![]), &args(json!({"elements": []})), &[], WIDE).unwrap_err();
        assert!(e.hint.unwrap().contains("Only the panel"));
        assert!(fill(&mut banner(PRODUCT, vec![]), &args(json!({"title": "x", "enabled": true})), &[], WIDE).is_ok());
    }

    #[test]
    fn a_link_is_an_address_or_a_page() {
        assert_eq!(link_in(" 928 ").unwrap(), json!({"page": "928", "value": ""}));
        assert_eq!(link_in("/sale/").unwrap(), json!({"page": "0", "value": "/sale/"}));
        assert!(link_in("tel:+380441234567").is_ok() && link_in("").is_ok());
        assert!(link_in("sale/").is_err() && link_in("javascript:alert(1)").is_err());
    }

    #[test]
    fn the_languages_of_a_call_are_those_of_the_store() {
        let sides = [side(3, "", json!({})), side(1, "", json!({}))];
        let of = |v: Value| langs_of(&args(v), &sides);
        assert_eq!(of(json!({})).unwrap(), [3, 1]);
        assert_eq!((of(json!({"lang": "uk"})).unwrap(), of(json!({"lang": "1"})).unwrap()), (vec![3], vec![1]));
        assert!(of(json!({"lang": "en"})).unwrap_err().hint.unwrap().contains("ua, ru"));
    }

    #[test]
    fn a_picture_of_a_wrong_size_gets_an_advice() {
        let b = banner(
            "image",
            vec![side(3, "", json!({"elements": [{"type": "text", "content": "Низ", "x": 5, "y": 95, "width": 0, "style": {"fontSize": 90}}]}))],
        );
        let png = |w: u8, h: u8| crate::net::File {
            filename: "a.png".into(),
            content_type: "image/png".into(),
            bytes: [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0".as_slice(), &[w, 0, 0, 0, h]].concat(),
        };
        let said = advice(&b, (1440, 576), Some(&png(100, 100)));
        assert!(said[0].contains("100x100") && said[1].contains("not be sharp") && said[2].contains("over the edge"), "{said:?}");
        assert!(advice(&banner("image", vec![side(3, "", json!({}))]), (200, 80), Some(&png(200, 80))).is_empty());
    }
}
