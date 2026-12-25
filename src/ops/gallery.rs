//! Ready designs of Horoshop: the gallery and the installation of one of them.

use super::banners::{Place, places};
use super::search::fold;
use super::{Ctx, Op, design};
use crate::access::{Level, Section};
use crate::admin::banners::Banner;
use crate::admin::gallery::{EMPTY_BANNERS, FILTERS};
use crate::admin::theme::whole_diff;
use crate::config::write_private;
use crate::error::{Kind, Result, bad_args, not_found, rejected};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use futures_util::future::try_join_all;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const GROUP: &str = "design";
const SHOWN: i64 = 20;

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_design_gallery", "Ready designs of Horoshop",
        "Searches the ready designs that fit this store: number, name, demo shop, picture of the home page. Also says which design the store has. Without a filter it lists the categories, colours and styles. horoshop_admin_design_apply installs one.",
        "галерея дизайнів готовий дизайн готовый шаблон тема оформлення підібрати подобрать вибрати выбрать",
        [
            opt("search", T::Str, "Number or a part of the name"), opt("category", T::Str, "What the shop sells: Одяг і взуття"),
            opt("color", T::Str, "Main colour: Чорний"), opt("style", T::Str, "Мінімалізм, Темний…"), opt("limit", T::Int, "Default 20"),
        ],
        gallery),
    op!(Destructive "horoshop_admin_design_apply", "Install a ready design",
        "Puts a design of the gallery on the store: colours, fonts, header, footer, blocks of the pages. Products, texts and the store's own CSS stay. Buyers see it at once. The banners of the store stay on in the places that the new design has. horoshop_admin_design_rollback with the changeId returns the old look and the banners.",
        "встановити дизайн установить дизайн змінити тему сменить шаблон оформлення поставити",
        [
            req("design", T::Id, "Number or name from horoshop_admin_design_gallery"),
            opt("keepBanners", T::Bool, "Default true. false: as in the panel, the banners go off and empty ones of the right size take their places"), DRY,
        ],
        apply)
        .touches(&[Section::Design, Section::Content]),
];

/// The id of a filter value by its name. One name of the gallery has a Latin «i» inside.
fn filter_id(all: &Value, what: &str, want: &str) -> Result<i64> {
    let same = |s: &str| fold(&s.replace('i', "і"));
    let want_same = same(want);
    let list: Vec<(i64, &str)> = all.as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_i64()?, x[1].as_str()?))).collect();
    let near: Vec<i64> = list.iter().filter(|(_, n)| same(n).contains(&want_same)).map(|(id, _)| *id).collect();
    match (list.iter().find(|(id, n)| same(n) == want_same || id.to_string() == want), near.as_slice()) {
        (Some((id, _)), _) | (None, [id]) => Ok(*id),
        _ => {
            Err(bad_args(format!("The gallery has no {what} «{want}»"))
                .hint(format!("It has: {}", list.iter().map(|(_, n)| *n).collect::<Vec<_>>().join("; "))))
        }
    }
}

/// A design by its number or by its name.
fn find<'a>(list: &'a [Value], want: &str) -> Result<&'a Value> {
    let want = want.trim().trim_start_matches(['№', '#']).trim();
    list.iter().find(|d| text_of(&d["number"]) == want || d["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(want))).ok_or_else(|| {
        not_found(format!("The gallery has no design «{want}» for this store")).hint("horoshop_admin_design_gallery shows the numbers and the names")
    })
}

/// What the answer says about a design. The id is only for the store.
fn shown(d: &Value) -> Value {
    json!({ "number": d["number"], "name": d["name"], "demo": d["demo"], "picture": d["picture"] })
}

fn now_of(now: Option<(i64, String)>, list: &[Value]) -> Value {
    let Some((number, at)) = now else { return Value::Null };
    let name = list.iter().find(|d| d["number"] == json!(number)).map(|d| d["name"].clone());
    json!({ "number": number, "name": name, "installed": at })
}

async fn gallery(c: &Ctx, a: &Args) -> Result<Value> {
    let asked: Vec<_> = FILTERS.iter().filter_map(|(name, _, param)| Some((*name, *param, a.str(name).filter(|s| !s.trim().is_empty())?))).collect();
    let word = a.str("search").map(|s| s.trim().to_lowercase()).unwrap_or_default();
    let names = async { if asked.is_empty() && !word.is_empty() { Ok(Value::Null) } else { c.admin().design_filters().await } };
    let (names, all, now) = tokio::try_join!(names, c.admin().designs(&[]), c.admin().design_now())?;
    let filters = asked.iter().map(|(name, param, want)| Ok((*param, filter_id(&names[*name], name, want)?))).collect::<Result<Vec<_>>>()?;
    let some = if filters.is_empty() { None } else { Some(c.admin().designs(&filters).await?) };
    let fits = |d: &&Value| text_of(&d["number"]) == word || d["name"].as_str().is_some_and(|n| n.to_lowercase().contains(&word));
    let found: Vec<Value> = some.as_deref().unwrap_or(&all).iter().filter(fits).map(shown).collect();
    let limit = a.int("limit").unwrap_or(SHOWN).clamp(1, 1000) as usize;
    let mut out = json!({ "now": now_of(now, &all), "total": all.len(), "found": found.len(), "designs": found.into_iter().take(limit).collect::<Vec<_>>() });
    if asked.is_empty() && word.is_empty() {
        let only = |l: &Value| l.as_array().into_iter().flatten().map(|x| x[1].clone()).collect::<Vec<_>>();
        out["filters"] = names.as_object().map(|m| m.iter().map(|(k, l)| (k.clone(), json!(only(l)))).collect::<Map<_, _>>()).into();
    }
    Ok(out)
}

/// What one change did with the banners, to take it back together with the design.
#[derive(Debug, Default, PartialEq)]
struct Kept {
    /// The id and the old values of what the change touched: on or off, the form.
    was: Vec<(i64, Option<bool>, Option<String>)>,
    /// The empty banners that came with the design, with what is in them.
    added: Vec<(i64, Value)>,
}

/// The texts, the picture and the link of a banner.
fn inside(b: &Banner) -> Value {
    b.sides.iter().map(|s| json!([s.title, s.settings])).collect()
}

/// True for the grey picture that comes with a design.
fn is_empty(b: &Banner) -> bool {
    b.sides.iter().filter_map(|s| s.picture()).all(|p| p.starts_with(EMPTY_BANNERS))
}

impl Kept {
    fn between(was: &[Banner], now: &[Banner]) -> Kept {
        let touched = |b: &Banner| {
            let old = was.iter().find(|x| x.id == b.id)?;
            let (on, form) = ((old.enabled != b.enabled).then_some(old.enabled), (old.template != b.template).then(|| old.template.clone()));
            (on.is_some() || form.is_some()).then_some((b.id, on, form))
        };
        let new = now.iter().filter(|b| is_empty(b) && !was.iter().any(|x| x.id == b.id));
        Kept { was: now.iter().filter_map(touched).collect(), added: new.map(|b| (b.id, inside(b))).collect() }
    }

    fn file(c: &Ctx, change: i64) -> PathBuf {
        c.store().dir.join("design").join(format!("{change}.banners.json"))
    }

    fn text(&self) -> String {
        json!({ "was": self.was, "added": self.added }).to_string()
    }

    fn parse(text: &[u8]) -> Option<Kept> {
        let v: Value = serde_json::from_slice(text).ok()?;
        let was = v["was"].as_array()?.iter().filter_map(|b| Some((b[0].as_i64()?, b[1].as_bool(), b[2].as_str().map(str::to_string))));
        let added = v["added"].as_array()?.iter().filter_map(|b| Some((b[0].as_i64()?, b[1].clone())));
        Some(Kept { was: was.collect(), added: added.collect() })
    }
}

/// Keeps what a change does with the banners under the `changeId` of the answer, so that a take-back
/// of this change returns them too. Other banners, and what a person does with them later, stay.
pub(super) fn keep(c: &Ctx, was: &[Banner], now: &[Banner], out: &mut Value) {
    let Some(change) = out["changeId"].as_i64() else { return };
    if let Err(e) = write_private(&Kept::file(c, change), Kept::between(was, now).text().as_bytes()) {
        out["notKept"] = json!(format!("The banners are not on this computer, so a take-back returns only the design: {e}"));
    }
}

/// The list with these banners in their new state.
pub(super) fn with(list: &[Banner], new: &[Banner]) -> Vec<Banner> {
    list.iter().map(|b| new.iter().find(|n| n.id == b.id).unwrap_or(b).clone()).collect()
}

/// What happens with the banners: the ones to save and the empty ones to take away.
#[derive(Debug, Default)]
struct Work {
    save: Vec<Banner>,
    away: Vec<Banner>,
    /// The new design has no place for these.
    homeless: Vec<Banner>,
}

/// The banners of the store go back on, in the form that the new design wants.
fn keep_on(before: &[Banner], now: &[Banner], places: &[Place]) -> Work {
    let mut w = Work { away: now.iter().filter(|b| !before.iter().any(|x| x.id == b.id) && is_empty(b)).cloned().collect(), ..Work::default() };
    for b in now.iter().filter(|b| !b.enabled && before.iter().any(|x| x.id == b.id && x.enabled)) {
        match places.iter().find(|p| p.section == b.section) {
            Some(p) => {
                let nth = w.save.iter().filter(|x| x.section == b.section).count();
                w.save.push(Banner { enabled: true, template: p.form_of(b, nth), ..b.clone() });
            }
            None => w.homeless.push(b.clone()),
        }
    }
    w
}

/// What returns the banners that one change touched.
fn give_back(kept: &Kept, now: &[Banner]) -> Work {
    let old = |b: &Banner| {
        let (_, on, form) = kept.was.iter().find(|(id, ..)| *id == b.id)?;
        let old = Banner { enabled: on.unwrap_or(b.enabled), template: form.clone().unwrap_or_else(|| b.template.clone()), ..b.clone() };
        (old != *b).then_some(old)
    };
    // An empty banner that a person filled is theirs now.
    let away = now.iter().filter(|b| kept.added.iter().any(|(id, was)| *id == b.id && *was == inside(b)));
    Work { save: now.iter().filter_map(old).collect(), away: away.cloned().collect(), homeless: Vec::new() }
}

/// Saves the banners in their new state.
pub(super) async fn save_all(c: &Ctx, list: &[Banner]) -> Result<()> {
    try_join_all(list.iter().map(|b| c.admin().banner_save(b, None))).await.map(|_| ())
}

/// Saves and takes away. Without the right to delete, an empty banner only goes off.
async fn do_work(c: &Ctx, w: &Work, may: Level) -> Result<()> {
    save_all(c, &w.save).await?;
    if may.has(Level::DELETE) {
        try_join_all(w.away.iter().map(|b| c.admin().banner_delete(b.id))).await?;
        return Ok(());
    }
    let off: Vec<Banner> = w.away.iter().filter(|b| b.enabled).map(|b| Banner { enabled: false, ..b.clone() }).collect();
    save_all(c, &off).await
}

fn brief(list: &[Banner]) -> Vec<Value> {
    list.iter().map(|b| json!({ "id": b.id, "section": b.section, "title": b.sides.first().map(|s| s.title.as_str()) })).collect()
}

async fn apply(c: &Ctx, a: &Args) -> Result<Value> {
    let admin = c.admin();
    let (list, before, banners, now) = tokio::try_join!(admin.designs(&[]), admin.design(), admin.banners(), admin.design_now())?;
    let d = find(&list, a.need("design")?)?;
    let stay = a.bool("keepBanners").unwrap_or(true);
    let on: Vec<Banner> = banners.iter().filter(|b| b.enabled).cloned().collect();
    let mut out = json!({ "design": shown(d), "now": now_of(now, &list) });
    if a.dry() {
        out["dryRun"] = json!(true);
        out["changes"] = json!("Colours, fonts, buttons, header, footer and the blocks of the pages, for computers and phones. Buyers see it at once");
        out["bannersNow"] = json!(brief(&on));
        out["bannersThen"] = json!(if stay { "Stay on where the new design has the same place" } else { "Go off, empty ones take their places" });
        return Ok(out);
    }
    let last = design::newest(c).await?;
    let sent = admin.design_apply(d["id"].as_i64().unwrap_or(0)).await;
    // Without an answer the store can still have the design: the second read decides.
    if let Err(e) = &sent
        && e.kind != Kind::Network
    {
        return Err(e.clone());
    }
    let (after, (history, _), fresh, now) = tokio::try_join!(admin.design(), admin.design_history(5), admin.banners(), admin.design_now())?;
    if now.map(|(n, _)| json!(n)).as_ref() != Some(&d["number"]) {
        return Err(sent.err().unwrap_or_else(|| rejected("The store took the request and still shows another design")));
    }
    let changes = whole_diff(&before, &after);
    let mut parts: Map<String, Value> = Map::new();
    for (path, ..) in &changes {
        let n = parts.entry(path.split('.').next().unwrap_or("").to_string()).or_insert(json!(0));
        *n = json!(n.as_u64().unwrap_or(0) + 1);
    }
    out["saved"] = json!(true);
    out["changedSettings"] = json!(parts);
    design::note_change(c, last, &history, &before, &changes, &mut out);
    let places = places(&after);
    if stay {
        let w = keep_on(&banners, &fresh, &places);
        out["banners"] = json!({ "stay": brief(&w.save), "noPlace": brief(&w.homeless) });
        // If the work stops in the middle, a take-back still turns every banner on.
        let half: Vec<Banner> = w.save.iter().map(|b| Banner { enabled: false, ..b.clone() }).collect();
        keep(c, &banners, &with(&fresh, &half), &mut out);
        // The design is already on the site: its changeId must reach the caller.
        match do_work(c, &w, c.level).await {
            Ok(()) => keep(c, &banners, &with(&fresh, &w.save), &mut out),
            Err(e) => out["banners"]["notDone"] = json!(format!("{e}. horoshop_admin_banners shows what is on")),
        }
        let free = |p: &&Place| p.on_home() && !w.save.iter().any(|b| b.section == p.section);
        out["banners"]["freePlaces"] = places.iter().filter(free).map(|p| json!({ "section": p.section, "picture": p.picture(0) })).collect();
    } else {
        keep(c, &banners, &fresh, &mut out);
        let ids = |on: bool| fresh.iter().filter(|b| b.enabled == on).map(|b| b.id).collect::<Vec<_>>();
        out["banners"] = json!({ "off": ids(false), "empty": ids(true) });
        out["next"] = json!("The empty banners are visible to buyers. Fill them with horoshop_admin_banner_update, or turn the old ones on");
    }
    Ok(out)
}

/// The banners that the take-back of a change returns. They are in the plan before it is done.
pub(super) async fn banners_back(c: &Ctx, change: i64, dry: bool, out: &mut Value) -> Result<bool> {
    let Some(kept) = std::fs::read(Kept::file(c, change)).ok().and_then(|text| Kept::parse(&text)) else { return Ok(false) };
    let now = c.admin().banners().await?;
    let w = give_back(&kept, &now);
    if w.save.is_empty() && w.away.is_empty() {
        return Ok(false);
    }
    // The banners are content: the right for the design alone does not change them.
    let may = c.hub.level(c.op, &c.store().name, &[Section::Content]);
    if !may.has(Level::WRITE_ONLY) {
        out["banners"] = json!("They stay as they are: this access may not change the content of the store");
        return Ok(false);
    }
    let (on, off): (Vec<Banner>, Vec<Banner>) = w.save.iter().cloned().partition(|b| b.enabled);
    out["banners"] = json!({ "on": brief(&on), "off": brief(&off), "emptyOnesGo": w.away.iter().map(|b| b.id).collect::<Vec<_>>() });
    if !dry {
        // The take-back is a change too, and it can be taken back.
        keep(c, &now, &with(&now, &w.save), out);
        if let Err(e) = do_work(c, &w, may).await {
            out["banners"]["notDone"] = json!(format!("{e}. The same call one more time returns the rest"));
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::banners::Side;

    fn banner(id: i64, section: &str, template: &str, enabled: bool, image: &str) -> Banner {
        let side = Side { lang: 3, iso: "uk".into(), title: format!("b{id}"), settings: json!({ "image": image }).to_string() };
        Banner { id, section: section.into(), template: template.into(), enabled, pages: vec!["1".into()], sides: vec![side], rank: id }
    }

    /// The home page after an installation: the old banners are off, the empty ones are on.
    fn installed() -> (Vec<Banner>, Vec<Banner>) {
        let empty = format!("{EMPTY_BANNERS}block/block_l.png");
        let before = vec![
            banner(1, "banner_line_1", "image", true, "/a.jpg"),
            banner(2, "banner_line_2", "image_2x", true, "/b.jpg"),
            banner(3, "banner_line_1", "image", false, "/c.jpg"),
        ];
        let mut now: Vec<Banner> = before.iter().map(|b| Banner { enabled: false, ..b.clone() }).collect();
        now.extend([banner(9, "banner_line_1", "image_cover", true, &empty), banner(10, "banner_line_3", "image", true, &empty)]);
        (before, now)
    }

    #[test]
    fn the_banners_of_the_store_stay_on_in_the_new_design() {
        let (before, now) = installed();
        let places = places(&json!({"banners": {"banner_line_1": {"skin": "cover", "props": {"size": "l"}}, "banner_line_3": {"skin": "block"}}}));
        let w = keep_on(&before, &now, &places);
        let saved: Vec<_> = w.save.iter().map(|b| (b.id, b.enabled, b.template.as_str())).collect();
        assert_eq!(saved, [(1, true, "image_cover")], "the picture takes the form of the new place, a banner that was off stays off");
        assert_eq!(w.away.iter().map(|b| b.id).collect::<Vec<_>>(), [9, 10], "no buyer sees an empty banner");
        assert_eq!(w.homeless.iter().map(|b| b.id).collect::<Vec<_>>(), [2]);
        let now = [banner(1, "banner_line_1", "product", false, "")];
        assert_eq!(keep_on(&before, &now, &places).save[0].template, "product", "a banner with products has one form");
    }

    fn state(list: &[Banner]) -> Vec<(i64, bool, &str)> {
        list.iter().map(|b| (b.id, b.enabled, b.template.as_str())).collect()
    }

    #[test]
    fn the_take_back_returns_every_banner_and_leaves_the_new_work() {
        let (before, mut now) = installed();
        let kept = Kept::between(&before, &now);
        assert_eq!(Kept::parse(kept.text().as_bytes()).as_ref(), Some(&kept));
        assert_eq!(kept.added.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [9, 10]);
        // A person writes a text over the grey picture of the second one.
        let mut v = now[4].sides[0].values();
        v.insert("elements".into(), json!([{ "content": "Знижка" }]));
        now[4].sides[0].set(v);
        let w = give_back(&kept, &now);
        assert_eq!(state(&w.save), [(1, true, "image"), (2, true, "image_2x")]);
        assert_eq!(w.away.iter().map(|b| b.id).collect::<Vec<_>>(), [9], "a person already filled the other one");
        assert!(give_back(&kept, &before).save.is_empty());
    }

    #[test]
    fn the_take_back_leaves_what_the_change_did_not_touch() {
        let before = [banner(1, "banner_line_1", "image", true, "/a.jpg"), banner(2, "banner_line_2", "image", true, "/b.jpg")];
        let formed = with(&before, &[Banner { template: "image_2x".into(), ..before[0].clone() }]);
        let kept = Kept::between(&before, &formed);
        // Later a person turns both off, and the first one gets one more form.
        let later = [Banner { enabled: false, template: "image_3x".into(), ..before[0].clone() }, Banner { enabled: false, ..before[1].clone() }];
        assert_eq!(state(&give_back(&kept, &later).save), [(1, false, "image")], "only the form goes back: the place gets its old form too");
        // The take-back can be taken back.
        let back = with(&formed, &give_back(&kept, &formed).save);
        assert_eq!(state(&give_back(&Kept::between(&formed, &back), &back).save), [(1, true, "image_2x")]);
        assert_eq!(Kept::between(&before, &before), Kept::default());
    }

    #[test]
    fn a_design_and_a_filter_are_found_by_the_words_of_a_person() {
        let list = [json!({"id": 438, "number": 473, "name": "Perloria"})];
        assert!(find(&list, "473").is_ok() && find(&list, "№ 473").is_ok() && find(&list, "perloria").is_ok());
        assert!(find(&list, "438").is_err(), "the inner id is not the number that people see");
        let styles = json!([[5, "Темний"], [6, "Свiтлий"], [7, "Одяг і взуття"], [8, "Одяг, сумки"]]);
        assert_eq!((filter_id(&styles, "style", "світлий").unwrap(), filter_id(&styles, "style", "взуття").unwrap()), (6, 7));
        let e = filter_id(&styles, "style", "одяг").unwrap_err();
        assert!(e.hint.unwrap().contains("Одяг і взуття; Одяг, сумки"), "two of them fit, so it asks");
    }
}
