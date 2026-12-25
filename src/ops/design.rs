//! The look of a store: theme settings, their history, the store's own CSS.

use super::records::{is_secret, masked};
use super::{Ctx, Op};
use crate::admin::theme::{Change, Styles, at, check_css, diff, old_values};
use crate::config::write_private;
use crate::error::{Error, Kind, Result, bad_args, needs_confirm, not_found, rejected};
use crate::html;
use crate::op;
use crate::output::short;
use crate::schema::{Args, DRY, T, opt, req};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const GROUP: &str = "design";
/// This part holds the keys of payment systems and has nothing to do with the look.
const HIDDEN: &str = "payment";
const MASK: &str = "••••";
const HISTORY: i64 = 20;
/// Characters of a long value in an answer.
const SHOWN: usize = 160;

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_design_get", "Read the design settings",
        "The settings of the theme: colours, fonts, buttons, blocks of the home page, header, footer. Without section it lists the sections. A value {source: db, field_name} lives in the store settings.",
        "дизайн тема кольори цвета шрифт кнопки шапка підвал подвал блоки головна главная",
        [opt("section", T::Str, "common, header, footer, homepage, catalog, product, mobile… or deeper: common.style.button")], get),
    op!(Write "horoshop_admin_design_set", "Change the design settings",
        "Merges a patch into one section: groups are merged, values and lists are replaced. Read the section first. The store builds its styles itself. A change can be taken back with horoshop_admin_design_rollback.",
        "дизайн змінити колір изменить цвет кнопки фон блок головна шапка",
        [
            req("section", T::Str, "Section or a deeper path: common.style"), req("patch", T::Map, "Only what changes: {\"button\":{\"color\":\"#fff\"}}"),
            opt("recompile", T::Bool, "true: build the styles one more time after the save"), DRY,
        ], set),
    op!(Read "horoshop_admin_design_history", "Changes of the design", "The last changes of the design settings with their ids and dates. canTakeBack: horoshop_admin_design_rollback can return the values from before this change.",
        "історія дизайну история дизайна зміни изменения відкат", [opt("limit", T::Int, "Default 20")], history),
    op!(Write "horoshop_admin_design_rollback", "Take a design change back",
        "Returns the values that the design had before one change of horoshop_admin_design_set. Give its changeId. The banners stay as they are. To do the change again, take the new changeId back.",
        "відкат дизайну откат дизайна повернути вернуть як було", [req("id", T::Int, "Id of the change"), DRY], rollback),
    op!(Read "horoshop_admin_css_get", "Read the store's own CSS",
        "The CSS that the owner added, for computers and for phones. available:false means that this store or this login has no CSS editor: the CSS is not known, not empty.",
        "css стилі стили свій", [], css_get),
    op!(Write "horoshop_admin_css_set", "Change the store's own CSS",
        "Replaces the CSS for computers or for phones. The side that you do not give stays. Checks brackets and quotes first. Read it before: a value replaces the whole text.",
        "css стилі стили змінити изменить",
        [opt("desktop", T::Str, "Full CSS for computers"), opt("mobile", T::Str, "Full CSS for phones"), opt("force", T::Bool, "true: write also when the current CSS reads empty or the check fails"), DRY],
        css_set),
];

/// The value without keys and passwords.
fn safe(name: &str, v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), safe(k, v))).collect()),
        Value::Array(l) => Value::Array(l.iter().map(|v| safe(name, v)).collect()),
        // A pointer to the settings names a field, the key itself is not here.
        Value::String(s) if is_secret(name) && !s.is_empty() => json!(masked(s)),
        v => v.clone(),
    }
}

fn check_section(section: &str) -> Result<()> {
    if section.split('.').next() == Some(HIDDEN) {
        return Err(
            bad_args("The section «payment» holds the keys of payment systems, it is closed here").hint("Payment options: horoshop_admin_checkout_option_set")
        );
    }
    Ok(())
}

async fn get(c: &Ctx, a: &Args) -> Result<Value> {
    let d = c.admin().design().await?;
    let Some(section) = a.str("section").filter(|s| !s.is_empty()) else {
        let list: Map<String, Value> = d
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| *k != HIDDEN && v.is_object())
            .map(|(k, v)| (k.clone(), json!(v.as_object().map(|m| m.keys().collect::<Vec<_>>()))))
            .collect();
        return Ok(json!({ "version": d["version"], "sections": list }));
    };
    check_section(section)?;
    let name = section.rsplit('.').next().unwrap_or("");
    Ok(json!({ "section": section, "value": safe(name, at(&d, section)?) }))
}

fn shown(v: &Value) -> Value {
    match v {
        Value::String(s) => json!(short(s, SHOWN)),
        Value::Object(_) | Value::Array(_) => {
            let text = v.to_string();
            if text.len() > 400 { json!(short(&text, SHOWN)) } else { v.clone() }
        }
        v => v.clone(),
    }
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    let section = a.need("section")?.trim_matches('.');
    check_section(section)?;
    let patch = Value::Object(a.map("patch").filter(|m| !m.is_empty()).ok_or_else(|| bad_args("patch is empty"))?.clone());
    if patch.to_string().contains(MASK) {
        return Err(bad_args("The patch has a hidden value (••••). Leave this field out"));
    }
    let before = c.admin().design().await?;
    let group = at(&before, section)?;
    if !group.is_object() {
        return Err(bad_args(format!("«{section}» is a value, not a group")).hint("Give the group above it as section and the name of the value in patch"));
    }
    let mut changes = Vec::new();
    diff(group, &patch, section, false, &mut changes);
    let mut out = json!({ "changes": rows(&changes) });
    let new: Vec<&str> = changes.iter().filter(|(_, was, _)| was.is_null()).map(|(p, ..)| p.as_str()).collect();
    if !new.is_empty() {
        out["newSettings"] = json!(new);
        out["note"] = json!("The theme does not have these settings yet. A wrong name changes nothing on the site");
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    if changes.is_empty() {
        return Ok(out);
    }
    let list = changes.iter().map(|(p, _, v)| (p.clone(), v.clone())).collect();
    save(c, &before, list, &changes, &mut out).await?;
    if a.flag("recompile") {
        c.admin().build_styles("ajax").await?;
    }
    Ok(out)
}

/// Writes the values, checks them and keeps the old ones on this computer, so that the change can be taken back.
async fn save(c: &Ctx, before: &Value, list: Vec<(String, Value)>, changes: &[Change], out: &mut Value) -> Result<()> {
    let newest = |items: &[Value]| items.first().and_then(|i| i["id"].as_i64()).unwrap_or(0);
    let last = newest(&c.admin().design_history(1).await?.0);
    c.admin().design_put(&list).await?;
    let (after, (items, _)) = tokio::try_join!(c.admin().design(), c.admin().design_history(5))?;
    let lost: Vec<&str> = list.iter().filter(|(p, v)| at(&after, p).ok() != Some(v)).map(|(p, _)| p.as_str()).collect();
    if !lost.is_empty() {
        return Err(Error::new(Kind::NotSaved, format!("The store did not keep: {}", lost.join(", "))).details(out.clone()));
    }
    out["saved"] = json!(true);
    // Another person can save the design at the same time: the first new change is ours.
    let Some(id) = items.iter().filter_map(|i| i["id"].as_i64()).filter(|id| *id > last).min() else { return Ok(()) };
    let paths: Vec<&str> = changes.iter().map(|(p, ..)| p.as_str()).collect();
    match write_private(&copy_file(c, id), Value::Object(old_values(before, &paths)).to_string().as_bytes()) {
        Ok(()) => out["changeId"] = json!(id),
        Err(e) => out["notKept"] = json!(format!("The old values are not on this computer, so the change cannot be taken back: {e}")),
    }
    Ok(())
}

/// The values from before one change of the design.
fn copy_file(c: &Ctx, id: i64) -> PathBuf {
    c.store().dir.join("design").join(format!("{id}.json"))
}

fn rows(changes: &[Change]) -> Vec<Value> {
    let name = |p: &str| p.rsplit('.').next().unwrap_or("").to_string();
    changes.iter().map(|(p, was, new)| json!({ "path": p, "from": shown(&safe(&name(p), was)), "to": shown(&safe(&name(p), new)) })).collect()
}

async fn history(c: &Ctx, a: &Args) -> Result<Value> {
    let limit = a.int("limit").unwrap_or(HISTORY).clamp(1, 100) as usize;
    let (items, total) = c.admin().design_history(limit).await?;
    let entry = |i: &Value| {
        let mut v = json!({ "id": i["id"], "date": i["createdAt"], "about": html::text(i["description"].as_str().unwrap_or("")) });
        if i["id"].as_i64().is_some_and(|id| copy_file(c, id).exists()) {
            v["canTakeBack"] = json!(true);
        }
        if i["isRolledBack"] == json!(true) {
            v["takenBackInPanel"] = json!(true);
        }
        v
    };
    Ok(json!({ "total": total, "changes": items.iter().take(limit).map(entry).collect::<Vec<_>>() }))
}

async fn rollback(c: &Ctx, a: &Args) -> Result<Value> {
    let id = a.int("id").unwrap_or(0);
    let copy = std::fs::read(copy_file(c, id)).ok().and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok());
    let old = copy.ok_or_else(|| {
        not_found(format!("This computer has no values from before the change {id}")).hint(
            "Only a change of horoshop_admin_design_set can be taken back here: use its changeId. Or write the old values with horoshop_admin_design_set. \
             The design editor of the panel can take back every change, but it switches the banners of the store off and puts empty ones in their place",
        )
    })?;
    let before = c.admin().design().await?;
    let mut changes = Vec::new();
    for (path, value) in &old {
        diff(at(&before, path).unwrap_or(&Value::Null), value, path, true, &mut changes);
    }
    let mut out = json!({ "takesBack": id, "changes": rows(&changes) });
    if a.dry() {
        out["dryRun"] = json!(true);
        return Ok(out);
    }
    if changes.is_empty() {
        out["note"] = json!("The design already has these values");
        return Ok(out);
    }
    save(c, &before, old.into_iter().collect(), &changes, &mut out).await?;
    Ok(out)
}

async fn css_get(c: &Ctx, _: &Args) -> Result<Value> {
    Ok(match c.admin().styles().await? {
        Some(s) => json!({ "available": true, "desktop": s.desktop, "mobile": s.mobile }),
        None => json!({ "available": false, "note": "This store or this login has no CSS editor. The store can still have its own CSS" }),
    })
}

fn same(a: &str, b: &str) -> bool {
    a.trim().replace("\r\n", "\n") == b.trim().replace("\r\n", "\n")
}

async fn css_set(c: &Ctx, a: &Args) -> Result<Value> {
    let sides = [("desktop", a.str("desktop")), ("mobile", a.str("mobile"))];
    if sides.iter().all(|(_, v)| v.is_none()) {
        return Err(bad_args("Pass desktop or mobile"));
    }
    let now =
        c.admin().styles().await?.ok_or_else(|| rejected("This store or this login has no CSS editor, so the current CSS is not known. Nothing is written"))?;
    let (mut changes, mut blocked) = (Vec::new(), Vec::new());
    for (name, wanted) in sides {
        let Some(css) = wanted else { continue };
        let old = if name == "desktop" { &now.desktop } else { &now.mobile };
        if same(old, css) {
            continue;
        }
        changes.push(json!({ "field": name, "from": short(old, SHOWN), "to": short(css, SHOWN), "bytes": [old.len(), css.len()] }));
        if let Err(why) = check_css(css) {
            blocked.push(format!("{name}, {why}"));
        }
        if old.trim().is_empty() {
            blocked.push(format!("The current CSS for {name} reads empty. If the site has its own CSS, this write removes it"));
        }
    }
    let mut out = json!({ "changes": changes });
    if a.dry() {
        out["dryRun"] = json!(true);
        if !blocked.is_empty() {
            out["blocked"] = json!(blocked);
        }
        return Ok(out);
    }
    if changes.is_empty() {
        return Ok(out);
    }
    if !blocked.is_empty() && !a.flag("force") {
        return Err(needs_confirm(blocked.join(". ")).hint("Pass force:true when this is right"));
    }
    let new = Styles { desktop: a.str("desktop").unwrap_or(&now.desktop).into(), mobile: a.str("mobile").unwrap_or(&now.mobile).into() };
    c.admin().styles_put(&new).await?;
    let after = c.admin().styles().await?.unwrap_or_default();
    if !same(&after.desktop, &new.desktop) || !same(&after.mobile, &new.mobile) {
        return Err(Error::new(Kind::NotSaved, "The store did not keep the CSS")
            .details(json!({ "desktopBytes": after.desktop.len(), "mobileBytes": after.mobile.len() })));
    }
    out["saved"] = json!(true);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_not_leave_the_design() {
        let v =
            safe("x", &json!({ "a": { "api_key": "secret-value" }, "novaposhta": [{ "token": "" }], "color": "#fff", "key_db": { "field_name": "np_key" } }));
        assert!(!v.to_string().contains("secret-value"));
        assert_eq!((&v["color"], &v["novaposhta"][0]["token"]), (&json!("#fff"), &json!("")));
        assert!(check_section("payment.liqPay").is_err() && check_section("common").is_ok());
    }
}
