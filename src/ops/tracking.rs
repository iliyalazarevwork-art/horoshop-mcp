//! Analytics and advertising services: Google Tag, Meta Pixel, TikTok and others.

use super::{Ctx, Op};
use crate::admin::edit::{Edit, Target};
use crate::admin::list::Query;
use crate::admin::{Form, kinds};
use crate::error::{Result, bad_args, needs_confirm, not_found};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req};
use futures_util::future::try_join_all;
use serde_json::{Value, json};

const GROUP: &str = "settings";
const KIND: &str = "marketing_services";
/// The word in a snippet that the store replaces with the id.
const ID_WORD: &str = "{SYSTEM_ID}";
const PLACES: [(&str, &str); 3] = [("1", "after_body"), ("2", "body_end"), ("3", "head")];

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_tracking_get", "Read the tracking services",
        "Google Tag (GA4, Ads), GTM, Meta Pixel, TikTok, eSputnik, Binotel: on or off, the id, the place in the page. Finds services without an id and ids of a wrong form. Free code is in horoshop_admin_settings_tracking.",
        "аналітика аналитика піксель пиксель facebook ga4 gtm google tiktok лічильник счетчик", [opt("onlyEnabled", T::Bool, "Default false")], read),
    op!(Write "horoshop_admin_tracking_set", "Set up a tracking service",
        "Turns a service on or off and sets its id. Warns when the id has a wrong form. Does not turn on a service that needs an id and has none.",
        "підключити аналітику подключить аналитику піксель пиксель facebook ga4 gtm google ads tiktok",
        [
            req("service", T::Str, "Name or id: GA4, Google Ads, GTM head, GTM noscript, Facebook Pixel, TikTok, eSputnik, Binotel"),
            opt("enabled", T::Bool, "The code is on the site"), opt("identifier", T::Str, "G-…, GTM-…, AW-…, the number of the pixel. Empty text clears it"),
            opt("position", T::Enum(&["head", "after_body", "body_end", "1", "2", "3"]), "Place of the code in the page"),
            opt("force", T::Bool, "true: turn it on without an id"), DRY,
        ], set),
];

struct Service {
    id: String,
    title: String,
    enabled: bool,
    identifier: String,
    needs_id: bool,
    place: &'static str,
}

impl Service {
    fn of(id: &str, f: &Form) -> Service {
        let v = |n: &str| f.show(&format!("names[{n}]")).unwrap_or_default();
        let code = v("position");
        Service {
            id: id.into(),
            title: v("title"),
            enabled: v("enabled") == "1",
            identifier: v("identifier"),
            needs_id: v("js_code").contains(ID_WORD),
            place: PLACES.iter().find(|(c, _)| *c == code).map_or("unknown", |(_, n)| n),
        }
    }

    fn json(&self) -> Value {
        let mut v = json!({ "id": self.id, "service": self.title, "enabled": self.enabled, "identifier": self.identifier, "position": self.place });
        let problems = self.problems();
        if !problems.is_empty() {
            v["problems"] = json!(problems);
        }
        v
    }

    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.enabled && self.needs_id && self.identifier.trim().is_empty() {
            out.push("It is on, but it has no id: a broken script stands on every page".to_string());
        }
        out.extend(wrong_id(&self.title, &self.identifier));
        out
    }
}

/// `GTM-` and `n` letters or digits.
fn has_form(id: &str, prefix: &str, min: usize, max: usize) -> bool {
    id.strip_prefix(prefix).is_some_and(|r| (min..=max).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
}

/// Why the id does not look right for this service. None also when the form is not known.
fn wrong_id(service: &str, id: &str) -> Option<String> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    if id.contains("://") || id.contains('/') || id.contains('.') {
        return Some(format!("«{id}» looks like an address, not like an id"));
    }
    let name = service.to_lowercase();
    let (ok, form) = if name.contains("gtm") {
        (has_form(id, "GTM-", 4, 10), "GTM-XXXXXXX")
    } else if name.contains("gtag") || name.contains("ga4") {
        let ok = has_form(id, "G-", 6, 14) || has_form(id, "AW-", 8, 13) || has_form(id, "GT-", 5, 13) || id.starts_with("UA-");
        (ok, "G-XXXXXXXXXX or AW-XXXXXXXXX")
    } else if name.contains("facebook") {
        ((14..=17).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()), "15 or 16 digits")
    } else if name.contains("tiktok") {
        (has_form(id, "", 16, 24), "about 20 capital letters and digits")
    } else {
        return None;
    };
    (!ok).then(|| format!("«{id}» does not look like an id of this service. It should be {form}"))
}

/// Other names of the services: a word that people use, and words of the title.
const ALIASES: &[(&str, &[&str])] = &[
    ("google analytics", &["gtag"]),
    ("analytics", &["gtag"]),
    ("google ads", &["gtag"]),
    ("adwords", &["gtag"]),
    ("meta pixel", &["pixel", "facebook"]),
    ("fb pixel", &["pixel", "facebook"]),
    ("google tag manager", &["gtm"]),
    ("відгуки google", &["customer", "reviews"]),
    ("gcr", &["customer", "reviews"]),
    ("tik tok", &["tiktok"]),
    ("e-sputnik", &["esputnik"]),
    ("бінотел", &["binotel"]),
    ("бинотел", &["binotel"]),
];

/// The services that the words of a person can mean.
fn matching<'a>(all: &'a [(String, String)], asked: &str) -> Vec<&'a (String, String)> {
    let q = asked.trim().to_lowercase();
    if let Some(one) = all.iter().find(|(id, t)| *id == q || t.to_lowercase() == q) {
        return vec![one];
    }
    let alias = ALIASES.iter().find(|(n, _)| *n == q).map(|(_, w)| w.iter().map(|s| s.to_string()).collect());
    let words: Vec<String> = alias.unwrap_or_else(|| q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect());
    all.iter()
        .filter(|(_, t)| {
            let t = t.to_lowercase();
            !words.is_empty() && words.iter().all(|w| t.contains(w.as_str()))
        })
        .collect()
}

async fn target(c: &Ctx, id: &str) -> Result<Target> {
    c.admin().target(kinds::find(KIND)?, id, None).await
}

/// Id and title of every service.
async fn services(c: &Ctx) -> Result<Vec<(String, String)>> {
    let l = c.admin().list(&Query::all(kinds::find(KIND)?.handler)).await?;
    // The title is the first cell with a text.
    Ok(l.rows
        .into_iter()
        .map(|r| {
            let t = r.cells.iter().find(|c| !c.is_empty()).cloned().unwrap_or_default();
            (r.id, t)
        })
        .collect())
}

async fn read(c: &Ctx, a: &Args) -> Result<Value> {
    let all = services(c).await?;
    let forms = try_join_all(all.iter().map(|(id, _)| async move { c.admin().form(&target(c, id).await?).await })).await?;
    let list: Vec<Service> = all.iter().zip(&forms).map(|((id, _), f)| Service::of(id, f)).filter(|s| s.enabled || !a.flag("onlyEnabled")).collect();
    let problems = list.iter().filter(|s| !s.problems().is_empty()).count();
    Ok(json!({ "services": list.iter().map(Service::json).collect::<Vec<_>>(), "withProblems": problems }))
}

async fn set(c: &Ctx, a: &Args) -> Result<Value> {
    let asked = a.need("service")?;
    let all = services(c).await?;
    let names = |l: &[&(String, String)]| l.iter().map(|(id, t)| format!("{id} «{t}»")).collect::<Vec<_>>().join(", ");
    let found = matching(&all, asked);
    let id = match found.as_slice() {
        [one] => one.0.clone(),
        [] => return Err(not_found(format!("The store has no service «{asked}»")).hint(format!("It has: {}", names(&all.iter().collect::<Vec<_>>())))),
        many => return Err(bad_args(format!("«{asked}» can be several services")).hint(format!("Give the id: {}", names(many)))),
    };
    let mut e = Edit::default();
    if let Some(v) = a.bool("enabled") {
        e.named("enabled", "names[enabled]", v);
    }
    if let Some(v) = a.str("identifier") {
        e.named("identifier", "names[identifier]", v.trim());
    }
    if let Some(p) = a.str("position") {
        let code = PLACES.iter().find(|(c, n)| *c == p || *n == p).map_or(p, |(c, _)| c);
        e.named("position", "names[position]", code);
    }
    if e.is_empty() {
        return Err(bad_args("Nothing to change: give enabled, identifier or position"));
    }
    let t = target(c, &id).await?;
    let form = c.admin().form(&t).await?;
    let mut after = Service::of(&id, &form);
    after.enabled = a.bool("enabled").unwrap_or(after.enabled);
    after.identifier = a.str("identifier").map_or(after.identifier, |s| s.trim().to_string());
    let without_id = (after.enabled && after.needs_id && after.identifier.is_empty() && !a.flag("force"))
        .then(|| format!("«{}» needs an id, and it has none. A broken script would stand on every page", after.title));
    if let (Some(why), false) = (&without_id, a.dry()) {
        return Err(needs_confirm(why).hint("Give identifier, or pass force:true"));
    }
    let (mut out, _) = c.admin().apply(&t, form, &e, a.dry()).await?;
    out["id"] = json!(id);
    out["service"] = json!(after.title);
    if let Some(why) = without_id {
        out["blocked"] = json!([format!("{why}. Give identifier, or pass force:true")]);
        return Ok(out);
    }
    let problems = after.problems();
    if !problems.is_empty() {
        out["warning"] = json!(problems.join(". "));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(String, String)> {
        [
            ("4", "GTM - Google Tag Manager (head)"),
            ("5", "Pixel Facebook"),
            ("8", "Facebook SDK for JavaScript"),
            ("10", "Google Tag - GA4, AW (gtag.js)"),
            ("12", "GTM - Google Tag Manager (noscript)"),
            ("13", "Google Customer Reviews (Відгуки клієнтів)"),
            ("14", "eSputnik"),
            ("15", "TikTok Pixel"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .to_vec()
    }

    #[test]
    fn people_name_a_service_in_their_own_words() {
        let all = all();
        let ids = |q: &str| matching(&all, q).iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>();
        for (q, id) in [
            ("GA4", "10"),
            ("Google Ads", "10"),
            ("GTM head", "4"),
            ("gtm noscript", "12"),
            ("Facebook Pixel", "5"),
            ("meta pixel", "5"),
            ("facebook sdk", "8"),
            ("TikTok", "15"),
            ("14", "14"),
            ("Google Customer Reviews", "13"),
        ] {
            assert_eq!(ids(q), [id], "{q}");
        }
        assert_eq!(ids("gtm"), ["4", "12"]);
        assert!(ids("yandex").is_empty());
    }

    #[test]
    fn a_wrong_id_is_named() {
        for (service, id) in [
            ("Google Tag - GA4, AW (gtag.js)", "G-ABC123DEF4"),
            ("Google Tag - GA4, AW (gtag.js)", "AW-123456789"),
            ("GTM - Google Tag Manager (head)", "GTM-ABC1234"),
            ("Pixel Facebook", "123456789012345"),
            ("Binotel Call Tracking", "whatever-1"),
            ("Pixel Facebook", ""),
        ] {
            assert_eq!(wrong_id(service, id), None, "{service} {id}");
        }
        assert!(wrong_id("Google Tag - GA4, AW (gtag.js)", "myshop.com.ua").unwrap().contains("address"));
        assert!(wrong_id("GTM - Google Tag Manager (head)", "G-ABC123DEF4").is_some());
        assert!(wrong_id("Pixel Facebook", "12ab").is_some());
    }

    #[test]
    fn a_service_that_is_on_without_an_id_is_a_problem() {
        let mut s = Service { id: "10".into(), title: "Google Tag (gtag.js)".into(), enabled: true, identifier: String::new(), needs_id: true, place: "head" };
        assert_eq!(s.problems().len(), 1);
        s.enabled = false;
        assert!(s.problems().is_empty());
    }
}
