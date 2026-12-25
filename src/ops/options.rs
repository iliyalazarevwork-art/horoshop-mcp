//! What the design editor of the panel can change: every setting with its name, its kind and its values.
//!
//! The design itself says only what a store has now. A model that guesses the other values breaks
//! the look, so the list of the editor is here.

use super::search::{Question, words};
use super::{Ctx, Op};
use crate::admin::theme::at;
use crate::error::Result;
use crate::op;
use crate::schema::{Args, T, opt, text_of};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const GROUP: &str = "design";
const SHOWN: i64 = 30;
/// An answer has this part of the points of the best one.
const CLOSE: f64 = 0.6;

pub const OPS: &[Op] = &[op!(Read "horoshop_admin_design_options", "Find a design setting",
    "Every setting that the design editor of the panel can change: its path, its name, the value now, the allowed values. Write it with horoshop_admin_design_set values={path: value}. Without search and section it counts the settings of each part.",
    "налаштування дизайну сайту колір шрифт розмір відступ тло фон рамка іконка картка шапка кнопка настройка дизайна сайта цвет размер отступ карточка какие можно",
    [
        opt("search", T::Str, "What to change: колір кнопки купити, шрифт, font"), opt("section", T::Str, "Only this part: header, mobile.catalog, common.style"),
        opt("limit", T::Int, "Default 30"),
    ], options)];

/// A part of the design where blocks stand.
pub struct Page {
    /// The word of a call.
    pub word: &'static str,
    /// The part of the design. For phones it is under `mobile`.
    pub root: &'static str,
    pub name: &'static str,
    words: &'static str,
}

const fn page(word: &'static str, root: &'static str, name: &'static str, words: &'static str) -> Page {
    Page { word, root, name, words }
}

pub const PAGES: [Page; 9] = [
    page("home", "homepage", "Головна", "главная home page"),
    page("header", "header", "Шапка", "хедер шапці"),
    page("menu", "menu", "Меню телефону", "мобильное меню"),
    page("footer", "footer", "Підвал", "подвал футер низ"),
    page("catalog", "catalog", "Сторінка категорії", "каталог категория список товаров"),
    page("categories", "catalogCategories", "Розділи каталогу", "разделы каталога"),
    page("product", "product", "Сторінка товару", "карточка товара картка"),
    page("brands", "brands", "Бренди", "бренды"),
    page("favorites", "favorites", "Обране", "избранное"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Choice,
    Flag,
    Color,
    Background,
    Border,
    Margin,
    Size,
}

/// The kind, its word in the list and how a value is written.
const KINDS: [(Kind, &str, &str); 7] = [
    (Kind::Choice, "choice", "one of the values"),
    (Kind::Flag, "flag", "true, false"),
    (Kind::Color, "color", "#rrggbb, rgba(0,0,0,0.5), transparent"),
    (Kind::Background, "background", "#rrggbb, none, linear-gradient(90deg, #fff, #eee), url(/content/…)"),
    (Kind::Border, "border", "1px solid #e1e1e1, none"),
    (Kind::Margin, "margin", "64px 0 32px (top, sides, bottom), or top, bottom, both"),
    (Kind::Size, "size", "200px, 0.05rem, 1/2, auto, none, normal"),
];

impl Kind {
    fn word(self) -> &'static str {
        KINDS.iter().find(|(k, ..)| *k == self).map_or("", |(_, w, _)| w)
    }

    fn format(self) -> &'static str {
        KINDS.iter().find(|(k, ..)| *k == self).map_or("", |(.., f)| f)
    }

    /// True when the editor could write this value.
    fn fits(self, v: &Value, choices: &[Value]) -> bool {
        let s = text_of(v);
        let one_of = |list: &[&str]| list.contains(&s.as_str());
        let color = || s.starts_with(['#']) || s.starts_with("rgb") || s.starts_with("hsl") || one_of(&["transparent", "inherit"]);
        let listed = choices.iter().any(|c| text_of(c) == s);
        match self {
            // A pointer to a setting of the store.
            _ if v.is_object() || listed => true,
            Kind::Choice => false,
            Kind::Flag => v.is_boolean(),
            Kind::Color => color(),
            Kind::Background => color() || s.contains("gradient(") || s.contains("url(") || one_of(&["none", "default"]),
            Kind::Border => s.contains("px") || one_of(&["none"]),
            Kind::Margin => s.contains("px") || one_of(&["top", "bottom", "both", "none", "0"]),
            Kind::Size => s.contains(|c: char| c.is_ascii_digit()) || one_of(&["auto", "none", "normal"]),
        }
    }
}

struct Setting {
    path: String,
    kind: Kind,
    /// The name that the panel shows in Ukrainian.
    name: String,
    choices: Vec<Value>,
    /// Words of the name, of the place and of the path.
    texts: [Vec<String>; 3],
}

struct Catalogue {
    blocks: Map<String, Value>,
    settings: Vec<Setting>,
}

static CATALOGUE: LazyLock<Catalogue> = LazyLock::new(|| {
    let mut v: Value = serde_json::from_str(include_str!("design_options.json")).unwrap_or_default();
    let blocks = v["blocks"].as_object().cloned().unwrap_or_default();
    let list = v["options"].as_array_mut().map(std::mem::take).unwrap_or_default();
    let settings = list.into_iter().filter_map(|row| read(&row, &blocks)).collect();
    Catalogue { blocks, settings }
});

/// One row of the list: path, kind, names in Ukrainian, Russian and English, values, more words.
fn read(row: &Value, blocks: &Map<String, Value>) -> Option<Setting> {
    let (path, kind) = (row[0].as_str()?, row[1].as_str()?);
    let of = |i: usize| row[i].as_str().unwrap_or("");
    let (names, more) = place_of(path, blocks);
    let words_of =
        [words(&format!("{} {} {} {}", of(2), of(3), of(4), of(6))), words(&format!("{} {more}", names.join(" "))), words(&path.replace(['.', '_'], " "))];
    Some(Setting {
        path: path.into(),
        kind: KINDS.iter().find(|(_, w, _)| *w == kind)?.0,
        name: names.into_iter().chain([of(2)]).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" · "),
        choices: row[5].as_array().cloned().unwrap_or_default(),
        texts: words_of,
    })
}

/// Where a setting works: «Телефон», «Шапка», «Перемикач мови», and other words for these places.
fn place_of<'a>(path: &'a str, blocks: &'a Map<String, Value>) -> (Vec<&'a str>, String) {
    let phone = path.strip_prefix("mobile.");
    let rest = phone.unwrap_or(path);
    let root = rest.split('.').next().unwrap_or("");
    let part = PAGES.iter().find(|p| p.root == root).map_or(("Весь сайт", "общее common"), |p| (p.name, p.words));
    let block = rest.split_once(".components.").and_then(|(_, b)| blocks.get(b.split('.').next()?));
    let lang = |i: usize| block.and_then(|b| b[i].as_str()).unwrap_or("");
    let names = [if phone.is_some() { "Телефон" } else { "" }, part.0, lang(0)].into_iter().filter(|n| !n.is_empty()).collect();
    (names, format!("{} {} {} {}", part.1, lang(1), lang(2), if phone.is_some() { "мобільна мобильная phone mobile" } else { "" }))
}

/// The name of a block for a person: by its own word, or by its type.
pub fn block_name(word: &str, kind: &str) -> Option<&'static str> {
    [word, kind].iter().find_map(|k| CATALOGUE.blocks.get(*k)?[0].as_str())
}

/// What the editor offers for this setting, when it would not write such a value.
pub fn doubt(path: &str, value: &Value) -> Option<Value> {
    let s = CATALOGUE.settings.iter().find(|s| s.path == path)?;
    if s.kind.fits(value, &s.choices) {
        return None;
    }
    Some(if s.kind == Kind::Choice { json!(s.choices) } else { json!(s.kind.format()) })
}

/// The settings for the words of a person, the best first. A setting far behind the best one is not an answer.
fn best<'a>(list: Vec<&'a Setting>, question: &Question) -> Vec<&'a Setting> {
    let places: Vec<Vec<f64>> = list.iter().map(|s| question.places(&s.texts, &[3.0, 2.0, 1.0])).collect();
    // «Колір» is in every third name, «кошик» is in a few: the rare word decides.
    let weight = |w: usize| {
        let n = places.iter().filter(|p| p[w] > 0.0).count();
        ((list.len() as f64 + 1.0) / (n as f64 + 1.0)).ln() + 0.3
    };
    let weights: Vec<f64> = (0..places.first().map_or(0, Vec::len)).map(weight).collect();
    let score = |p: &Vec<f64>| p.iter().zip(&weights).map(|(p, w)| p * w).sum::<f64>();
    let mut rated: Vec<(f64, &Setting)> = places.iter().map(score).zip(list.iter().copied()).collect();
    let top = rated.iter().map(|(s, _)| *s).fold(0.0, f64::max);
    rated.retain(|(s, _)| *s > 0.0 && *s >= top * CLOSE);
    rated.sort_by(|a, b| b.0.total_cmp(&a.0));
    rated.into_iter().map(|(_, s)| s).collect()
}

fn under(path: &str, section: &str) -> bool {
    path.strip_prefix(section).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

async fn options(c: &Ctx, a: &Args) -> Result<Value> {
    let design = c.admin().design().await?;
    // An older design can miss a setting: a write there changes nothing.
    let has: Vec<&Setting> = CATALOGUE.settings.iter().filter(|s| at(&design, &s.path).is_ok()).collect();
    let section = a.str("section").map(|s| s.trim_matches('.')).filter(|s| !s.is_empty());
    let question = a.str("search").map(Question::of).filter(|q| !q.is_empty());
    if section.is_none() && question.is_none() {
        let mut parts: Map<String, Value> = Map::new();
        for s in &has {
            let deep = if s.path.starts_with("mobile.") { 2 } else { 1 };
            let part = s.path.split('.').take(deep).collect::<Vec<_>>().join(".");
            let n = parts.entry(part).or_insert(json!(0));
            *n = json!(n.as_u64().unwrap_or(0) + 1);
        }
        return Ok(json!({ "total": has.len(), "sections": parts, "next": "Give search or section" }));
    }
    if let Some(s) = section {
        at(&design, s)?;
    }
    let list: Vec<&Setting> = has.into_iter().filter(|s| section.is_none_or(|x| under(&s.path, x))).collect();
    let found = match &question {
        Some(q) => best(list, q),
        None => list,
    };
    let shown: Vec<&Setting> = found.iter().take(a.int("limit").unwrap_or(SHOWN).clamp(1, 1000) as usize).copied().collect();
    let row = |s: &&Setting| {
        let mut v = json!({ "path": s.path, "name": s.name, "now": at(&design, &s.path).cloned().unwrap_or_default() });
        if s.kind == Kind::Choice {
            v["values"] = json!(s.choices);
        } else {
            v["kind"] = json!(s.kind.word());
            let words: Vec<&Value> = s.choices.iter().filter(|c| !s.kind.format().contains(&text_of(c))).collect();
            if !words.is_empty() {
                v["also"] = json!(words);
            }
        }
        v
    };
    let kinds: Map<String, Value> = KINDS
        .iter()
        .filter(|(k, ..)| *k != Kind::Choice && shown.iter().any(|s| s.kind == *k))
        .map(|(_, word, format)| (word.to_string(), json!(format)))
        .collect();
    Ok(json!({ "found": found.len(), "options": shown.iter().map(row).collect::<Vec<_>>(), "kinds": kinds }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(question: &str) -> Vec<&'static str> {
        best(CATALOGUE.settings.iter().collect(), &Question::of(question)).iter().take(5).map(|s| s.path.as_str()).collect()
    }

    #[test]
    fn the_whole_list_is_read() {
        assert_eq!((CATALOGUE.settings.len(), CATALOGUE.blocks.len()), (418, 89));
        for s in &CATALOGUE.settings {
            assert!(s.name.contains(" · ") && (s.kind != Kind::Choice || s.choices.len() > 1), "{}", s.path);
        }
    }

    /// The questions are the words of store owners.
    #[test]
    fn a_setting_is_found_by_the_words_of_a_person() {
        for (question, path) in [
            ("шрифт", "common.style.text.typeface"),
            ("іконка кошика в шапці", "header.components.cart.icon"),
            ("иконка корзины на телефоне", "mobile.header.components.cart.icon"),
            ("цвет ссылок", "common.style.link.color"),
            ("баннер под шапкой", "header.homepage_banner_overlap"),
            ("стиль мінікартки", "catalog.components.products.miniCardType"),
            ("logo width", "header.components.logo.width"),
            ("колір кнопки купити", "common.style.button.special.background"),
            ("цвет кнопки купить", "common.style.button.special.background"),
            ("фон верхнього рядка шапки", "header.style.top_line.background"),
            ("липкая шапка", "header.fixed"),
            ("цвет ценника со скидкой", "common.style.price.color_new"),
            ("колір підвалу", "footer.style.background"),
            ("розмір назви товару в картці", "catalog.components.products.style.title.fontSize"),
        ] {
            assert!(top(question).contains(&path), "{question}: {:?}", top(question));
        }
    }

    #[test]
    fn a_value_that_the_editor_does_not_offer_gets_a_doubt() {
        let ok = |path: &str, v: Value| doubt(path, &v).is_none();
        assert!(ok("header.components.cart.icon", json!("bag")) && !ok("header.components.cart.icon", json!("rocket")));
        assert!(ok("header.style.middle_line.padding_top", json!(8)) && ok("header.style.middle_line.padding_top", json!("8")));
        assert!(
            ok("common.style.link.color", json!("#fff"))
                && ok("common.style.link.color", json!("rgba(0, 0, 0, 0.5)"))
                && !ok("common.style.link.color", json!("червоний"))
        );
        assert!(ok("common.style.link.border", json!("1px solid #e1e1e1")) && !ok("common.style.link.border", json!("yes")));
        assert!(ok("header.components.lang_menu.show_icon", json!(true)) && !ok("header.components.lang_menu.show_icon", json!("так")));
        assert!(ok("no.such.setting", json!("x")), "only the settings of the list are known");
    }
}
