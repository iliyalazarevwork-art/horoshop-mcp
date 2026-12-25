//! Texts, buttons and small pictures over a banner, as the editor of the panel keeps them.
//!
//! A model does not see the picture, so the answer says what a person would see: letters that
//! are too small on a phone, a text over the edge, two texts on each other.

use super::banners::{Size, link_in, link_out};
use crate::error::{Result, bad_args};
use crate::schema::{Args, Param, T, opt, text_of};
use serde_json::{Value, json};

/// The store takes no more elements over one picture.
const ELEMENTS: usize = 12;
/// The width of a banner on a phone, and the smallest letters that a person reads there.
const PHONE: f64 = 370.0;
const READABLE: f64 = 10.0;
/// The letters of a headline, of the next texts and of a button: parts of the width of a wide
/// place, of the width of a narrow one, and of the height.
const HEADLINE: [f64; 3] = [0.06, 0.085, 0.2];
const TEXT: [f64; 3] = [0.034, 0.05, 0.11];
const BUTTON: [f64; 3] = [0.032, 0.042, 0.107];
/// Two and more banners stand side by side in a narrow place.
const NARROW: u32 = 720;
/// A letter is about this wide, a part of its height.
const LETTER: f64 = 0.52;
const LINE: f64 = 1.2;
/// The elements without a place of their own stand in this part of the height.
const BOTTOM: f64 = 0.94;

pub const PARAMS: &[Param] = &[
    opt("id", T::Str, "Of an element that is already there: what you do not name stays"),
    opt("type", T::Enum(&["text", "button", "image"]), "Default text"),
    opt("text", T::Str, ""),
    opt("image", T::Str, "Address in the store, from horoshop_admin_upload_image"),
    opt("x", T::Num, "Left edge, % of the banner. Default 5"),
    opt("y", T::Num, "Top edge, %. Default: under the element before it"),
    opt("width", T::Num, "%. Default: a text goes to the right edge, a button is as wide as its text"),
    opt("size", T::Num, "Letters, px on a computer. On a phone they get smaller with the banner. The default fits and is readable on both"),
    opt("color", T::Str, "#rrggbb"),
    opt("background", T::Str, "#rrggbb"),
    opt("radius", T::Num, "Corners, px"),
    opt("bold", T::Bool, "Default true"),
    opt("align", T::Enum(&["left", "center", "right"]), ""),
    opt("link", T::Str, "Where a click goes"),
    opt("newTab", T::Bool, ""),
];

const OF_ELEMENT: &[(&str, &str)] =
    &[("size", "fontSize"), ("color", "color"), ("background", "backgroundColor"), ("radius", "borderRadius"), ("align", "textAlign")];

fn number(n: f64) -> Value {
    if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
}

/// The letters of a new element before anybody looks whether it fits.
fn letters(kind: &str, headline: bool, place: Size) -> f64 {
    let [wide, narrow, height] = match kind {
        "image" => return 0.0,
        "button" => BUTTON,
        _ if headline => HEADLINE,
        _ => TEXT,
    };
    (f64::from(place.0) * if place.0 <= NARROW { narrow } else { wide }).min(f64::from(place.1) * height)
}

/// A new element, as the editor of the panel makes it. Only the letters are bigger: they must be readable on a phone.
fn blank(kind: &str, size: f64) -> Value {
    let style = |size: f64, color: &str, back: &str, opacity: i64, radius: i64, pad: (i64, i64)| {
        json!({ "fontFamily": "", "fontSize": number(size.round()), "letterSpacing": 0, "lineHeight": 1.2, "fontWeight": "bold", "fontStyle": "normal",
            "textTransform": "none", "textAlign": if kind == "text" { "left" } else { "center" }, "color": color, "backgroundColor": back,
            "backgroundOpacity": opacity, "borderColor": "none", "borderRadius": radius, "paddingX": pad.0, "paddingY": pad.1 })
    };
    let (wide, style) = match kind {
        "button" => (0, style(size, "#ffffff", "#000000", 1, 8, (120, 60))),
        "image" => (20, style(size, "transparent", "transparent", 0, 0, (0, 0))),
        _ => (90, style(size, "#000000", "none", 0, 0, (0, 0))),
    };
    json!({ "type": kind, "x": 5, "y": 15, "width": wide, "height": 0, "rotation": 0, "style": style, "content": "" })
}

/// What a call left to this server: the place of a new element and its letters.
#[derive(Debug, Default, Clone, Copy)]
struct Free {
    y: bool,
    size: Option<f64>,
}

/// The letters that nobody chose, as big as the width allows. A long button gets smaller alone.
fn by_width(e: &mut Value, size: f64, place: Size) -> f64 {
    let least = size.min(smallest(place));
    let mut now = size;
    loop {
        e["style"]["fontSize"] = number(now.round());
        if now <= least || area(e, place)[2] <= f64::from(place.0) {
            return now;
        }
        now = (now - 1.0).max(least);
    }
}

/// Puts the elements without a place under each other. When they do not fit, the letters
/// that nobody chose get smaller, but a person can still read them on a phone.
fn stand(list: &mut [Value], free: &[Free], place: Size) {
    let (width, height) = (f64::from(place.0), f64::from(place.1));
    let top = (height * 0.15).min(width * 0.1);
    let free: Vec<Free> = list.iter_mut().zip(free).map(|(e, f)| Free { size: f.size.map(|size| by_width(e, size, place)), ..*f }).collect();
    let mut part = 1.0;
    loop {
        let mut done: Vec<([f64; 4], f64)> = Vec::new();
        let mut fits = true;
        for (e, f) in list.iter_mut().zip(&free) {
            if let Some(size) = f.size {
                e["style"]["fontSize"] = number((size * part).max(size.min(smallest(place))).round());
            }
            let size = e["style"]["fontSize"].as_f64().unwrap_or(0.0);
            if f.y {
                let [left, _, right, _] = area(e, place);
                let over = done.iter().filter(|([l, _, r, _], _)| left.max(*l) < right.min(*r));
                // A button stands apart from the text, two texts stand together.
                let space = |above: f64| if e["type"] == "button" { (above * 0.55).max(size) } else { above.max(size) * 0.25 };
                let y = over.map(|([.., bottom], above)| bottom + space(*above)).fold(top, f64::max);
                e["y"] = number((y / height * 1000.0).round() / 10.0);
            }
            if e["type"] != "image" {
                let spot = area(e, place);
                // The letters do not get smaller for an element that the call itself put too low.
                fits &= !f.y || spot[3] <= height * BOTTOM;
                done.push((spot, size));
            }
        }
        if fits || part < 0.4 || free.iter().all(|f| f.size.is_none()) {
            return;
        }
        part -= 0.05;
    }
}

/// The smallest letters that a person reads on a phone, where the whole banner is smaller.
fn smallest(place: Size) -> f64 {
    (READABLE * f64::from(place.0) / PHONE).ceil()
}

/// The elements that a call describes. `old` are the elements of this language. `own`: the call changes the texts of this language.
pub fn elements(asked: &[Value], old: &[Value], own: bool, place: Size) -> Result<Vec<Value>> {
    if asked.len() > ELEMENTS {
        return Err(bad_args(format!("{} elements, the store takes up to {ELEMENTS}", asked.len())));
    }
    let (mut out, mut free): (Vec<Value>, Vec<Free>) = (Vec::new(), Vec::new());
    for (i, a) in asked.iter().enumerate() {
        let a = Args(a.as_object().cloned().unwrap_or_default());
        let known = a.str("id").map(|id| {
            old.iter()
                .find(|e| e["id"] == id)
                .ok_or_else(|| bad_args(format!("The banner has no element «{id}»")).hint("horoshop_admin_banners shows the ids. A new element has no id"))
        });
        let known = known.transpose()?;
        let kind = a.str("type").unwrap_or("text");
        let size = letters(kind, !out.iter().any(|e| e["type"] == "text"), place);
        let mut e = known.cloned().unwrap_or_else(|| blank(kind, size));
        if known.is_none() {
            let free = (1..).map(|n| format!("e{n}")).find(|id| !old.iter().chain(&out).any(|e| e["id"] == id.as_str()));
            e["id"] = json!(free);
        }
        e["zIndex"] = json!(i + 1);
        for side in ["x", "y", "width"] {
            if let Some(n) = a.num(side) {
                e[side] = number(n);
            }
        }
        if known.is_none() && e["type"] == "text" && a.has("x") && !a.has("width") {
            // The store lets a long text go over the edge.
            e["width"] = number((95.0 - a.num("x").unwrap_or(0.0)).max(5.0));
        }
        for (param, field) in OF_ELEMENT {
            if let Some(v) = a.get(param) {
                e["style"][*field] = v.as_f64().map_or_else(|| v.clone(), number);
            }
        }
        if let Some(back) = a.str("background") {
            e["style"]["backgroundOpacity"] = json!(i64::from(!matches!(back, "" | "none" | "transparent")));
        }
        if let Some(bold) = a.bool("bold") {
            e["style"]["fontWeight"] = json!(if bold { "bold" } else { "normal" });
        }
        if own || known.is_none() {
            if let Some(text) = a.str(if e["type"] == "image" { "image" } else { "text" }) {
                e["content"] = json!(text);
            }
            if let Some(link) = a.str("link") {
                e["link"] = link_in(link)?;
                e["link"]["target"] = json!(false);
            }
        }
        if let (Some(tab), true) = (a.bool("newTab"), e["link"].is_object()) {
            e["link"]["target"] = json!(tab);
        }
        if text_of(&e["content"]).trim().is_empty() {
            return Err(bad_args(format!("elements[{i}] is empty: give text, or image for a picture")));
        }
        free.push(if known.is_some() { Free::default() } else { Free { y: !a.has("y"), size: (!a.has("size") && kind != "image").then_some(size) } });
        out.push(e);
    }
    stand(&mut out, &free, place);
    Ok(out)
}

pub fn element_out(e: &Value) -> Value {
    let style = &e["style"];
    let kind = text_of(&e["type"]);
    let mut out = json!({ "id": e["id"], "type": kind, "x": e["x"], "y": e["y"] });
    out[if kind == "image" { "image" } else { "text" }] = e["content"].clone();
    if e["width"] != json!(0) {
        out["width"] = e["width"].clone();
    }
    for (param, field) in OF_ELEMENT.iter().filter(|_| kind != "image") {
        if !matches!(text_of(&style[*field]).as_str(), "" | "0" | "none" | "transparent") {
            out[*param] = style[*field].clone();
        }
    }
    if kind != "image" && style["fontWeight"] != "bold" {
        out["bold"] = json!(false);
    }
    let link = link_out(&e["link"]);
    if !link.is_empty() {
        out["link"] = json!(link);
    }
    out
}

/// How many lines a text takes. A browser breaks a line only at a usual space.
fn lines(text: &str, letters_in_line: f64) -> f64 {
    let of = |line: &str| {
        let (mut n, mut used) = (1.0, 0.0);
        for word in line.split(' ').map(|w| w.chars().count() as f64) {
            if used > 0.0 && used + 1.0 + word > letters_in_line {
                (n, used) = (n + 1.0, word);
            } else {
                used += word + if used > 0.0 { 1.0 } else { 0.0 };
            }
        }
        n
    };
    text.lines().map(of).sum()
}

/// About where a text or a button is, in px: left, top, right, bottom.
fn area(e: &Value, place: Size) -> [f64; 4] {
    let part = |side: &str, whole: u32| e[side].as_f64().unwrap_or(0.0) / 100.0 * f64::from(whole);
    let (x, y, size) = (part("x", place.0), part("y", place.1), e["style"]["fontSize"].as_f64().unwrap_or(0.0));
    let text = text_of(&e["content"]);
    let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * LETTER * size;
    if e["type"] == "button" {
        let pad = |side: &str| e["style"][side].as_f64().unwrap_or(0.0) / 100.0 * size;
        return [x, y, x + (longest + 2.0 * pad("paddingX")).max(part("width", place.0)), y + LINE * size + 2.0 * pad("paddingY")];
    }
    let room = if e["width"] == json!(0) { longest.max(1.0) } else { part("width", place.0) };
    let word = text.split([' ', '\n']).map(|w| w.chars().count()).max().unwrap_or(0) as f64 * LETTER * size;
    let rows = lines(&text, (room / (LETTER * size).max(0.1)).floor());
    let free = (room - longest).max(0.0);
    let left = x + match e["style"]["textAlign"].as_str() {
        Some("center") => free / 2.0,
        Some("right") => free,
        _ => 0.0,
    };
    [left, y, left + longest.min(room).max(word), y + rows * LINE * size]
}

/// What a person would not like on the site.
pub fn advice(elements: &[Value], place: Size) -> Vec<String> {
    let (width, height) = place;
    let mut out = Vec::new();
    let texts: Vec<(String, [f64; 4], f64)> = elements
        .iter()
        .filter(|e| e["type"] != "image")
        .map(|e| (text_of(&e["content"]), area(e, place), e["style"]["fontSize"].as_f64().unwrap_or(0.0)))
        .collect();
    for (i, (text, [left, top, right, bottom], size)) in texts.iter().enumerate() {
        if *size < smallest(place) {
            out.push(format!("«{text}» is hard to read on a phone: take size {} or more", smallest(place)));
        }
        if *right > f64::from(width) * 1.01 || *bottom > f64::from(height) * 1.01 {
            out.push(format!("«{text}» goes over the edge of the banner: move it, or take a smaller size"));
        }
        for (other, [l, t, r, b], _) in &texts[i + 1..] {
            if left.max(*l) < right.min(*r) && top.max(*t) < bottom.min(*b) {
                out.push(format!("«{text}» and «{other}» lie on each other"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Size = (1440, 432);

    fn new(list: Value, place: Size) -> Vec<Value> {
        elements(list.as_array().unwrap(), &[], true, place).unwrap()
    }

    #[test]
    fn a_text_over_the_picture_is_readable_and_stays_inside() {
        let button = json!({"type": "button", "text": "Дивитись", "background": "#ffd400", "link": "/sale/", "newTab": true});
        let e = new(json!([{"text": "Знижка"}, button, {"text": "Довгий", "x": 60.5}]), WIDE);
        assert_eq!((&e[0]["id"], &e[0]["style"]["fontSize"], &e[0]["width"]), (&json!("e1"), &json!(86), &json!(90)));
        assert_eq!((&e[1]["style"]["backgroundOpacity"], &e[1]["width"]), (&json!(1), &json!(0)));
        assert_eq!(e[1]["link"], json!({"page": "0", "value": "/sale/", "target": true}));
        assert_eq!((&e[2]["x"], &e[2]["width"], &e[2]["zIndex"]), (&json!(60.5), &json!(34.5), &json!(3)));
        assert!(elements(&[json!({"x": 5})], &[], true, WIDE).is_err(), "no text");
        assert!(elements(&vec![json!({"text": "a"}); 13], &[], true, WIDE).is_err());
    }

    #[test]
    fn elements_without_a_place_stand_under_each_other() {
        let y = |e: &Value| e["y"].as_f64().unwrap();
        let e = new(json!([{"text": "Чохли"}, {"text": "Для всіх телефонів"}, {"type": "button", "text": "Обрати"}]), (480, 720));
        assert!(y(&e[0]) < 10.0 && y(&e[0]) < y(&e[1]) && y(&e[1]) < y(&e[2]) && y(&e[2]) < 30.0, "the button is near the text, also in a high banner: {e:?}");
        assert!(e[0]["style"]["fontSize"].as_f64() > e[1]["style"]["fontSize"].as_f64(), "only the first text is a headline");
        let beside = new(json!([{"text": "Ліворуч", "width": 40}, {"text": "Праворуч", "x": 50}]), WIDE);
        assert_eq!(beside[0]["y"], beside[1]["y"], "nothing is over the second one");
        let chosen = new(json!([{"text": "Знижка 20 % на все до кінця тижня", "size": 100, "y": 40}, {"type": "button", "text": "Далі", "y": 85}]), WIDE);
        assert_eq!((&chosen[0]["style"]["fontSize"], &chosen[0]["y"], &chosen[1]["y"]), (&json!(100), &json!(40), &json!(85)), "what a call names stays");
    }

    #[test]
    fn one_element_in_a_bad_place_does_not_make_the_others_small() {
        let sizes = |button: Value| {
            let e = new(json!([{"text": "Знижка"}, button]), WIDE);
            (e[0]["style"]["fontSize"].clone(), e[1]["style"]["fontSize"].clone())
        };
        assert_eq!(sizes(json!({"type": "button", "text": "Далі", "y": 85})), (json!(86), json!(46)), "too low");
        assert_eq!(sizes(json!({"type": "button", "text": "Обрати подарунок", "x": 68})).0, json!(86), "the button alone gets smaller");
    }

    #[test]
    fn lines_break_only_at_a_usual_space() {
        assert_eq!((lines("Знижка 20 % на все", 9.0), lines("Знижка 20\u{a0}% на все", 9.0)), (2.0, 3.0));
        assert_eq!((lines("один\nдва", 50.0), lines("", 5.0)), (2.0, 0.0));
    }

    #[test]
    fn an_element_with_an_id_keeps_what_the_call_does_not_name() {
        let old = new(json!([{"text": "Старий", "size": 50, "color": "#ff0000"}]), WIDE);
        let change = |own: bool| elements(&[json!({"id": "e1", "text": "Новий", "y": 40}), json!({"text": "Ще"})], &old, own, WIDE).unwrap();
        let (own, other) = (change(true), change(false));
        assert_eq!((&own[0]["content"], &own[0]["y"]), (&json!("Новий"), &json!(40)));
        assert_eq!((&own[0]["style"]["color"], &own[0]["style"]["fontSize"]), (&json!("#ff0000"), &json!(50)));
        assert_eq!((&other[0]["content"], &other[0]["y"]), (&json!("Старий"), &json!(40)), "another language keeps its text and gets the new place");
        assert_eq!((&own[1]["id"], &other[1]["content"]), (&json!("e2"), &json!("Ще")));
        assert!(elements(&[json!({"id": "e7", "text": "x"})], &old, true, WIDE).is_err());
    }

    #[test]
    fn a_text_that_does_not_fit_gets_an_advice() {
        let of = |list: Value, place: Size| advice(&new(list, place), place);
        let both = json!([{"text": "Знижка 20 % на все до неділі"}, {"type": "button", "text": "Обрати подарунок"}]);
        let three =
            json!([{"text": "Знижка 20 % на все до неділі"}, {"text": "Чохли, кабелі та скло для телефонів"}, {"type": "button", "text": "Обрати подарунок"}]);
        let long = json!([{"text": "Знижка 20 % на все до кінця цього тижня і ще трохи далі, до самої неділі"}, {"type": "button", "text": "Далі"}]);
        for place in [WIDE, (1440, 576), (1920, 600), (960, 432), (720, 432), (480, 720), (480, 240), (480, 216)] {
            for list in [&both, &three, &long] {
                assert_eq!(of(list.clone(), place), Vec::<String>::new(), "the default look must be good in {place:?}: {list}");
            }
        }
        let fixed = json!([{"text": "Знижка 20 % на все до кінця цього тижня", "size": 90}, {"type": "button", "text": "Далі", "y": 30}]);
        assert!(of(fixed, WIDE)[0].contains("lie on each other"));
        assert!(of(json!([{"text": "Внизу", "y": 90, "size": 86}]), WIDE)[0].contains("over the edge"));
        assert!(of(json!([{"type": "button", "text": "Дуже довга кнопка", "x": 80, "size": 46}]), WIDE)[0].contains("over the edge"));
        assert!(of(json!([{"text": "Ліворуч", "width": 40}, {"text": "Праворуч", "x": 50}]), WIDE).is_empty());
        let small = of(json!([{"text": "Дрібно", "size": 20}]), WIDE);
        assert!(small[0].contains("«Дрібно»") && small[0].contains("39") && small.len() == 1, "{small:?}");
    }
}
