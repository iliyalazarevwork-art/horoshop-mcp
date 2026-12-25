//! Changes one record: read the form, plan «was → will be», save, read again.
//!
//! The panel says «saved» also when it dropped a value. So a write is done only
//! when the second read shows the new value.

use super::form::{Form, Val};
use super::session::{Admin, CHECKCODE};
use crate::error::{Error, Kind, Result, bad_args, needs_confirm, not_found, rejected};
use crate::net::{File, Req};
use crate::output::short;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// A text over this length is shown as its start and its end.
const LONG: usize = 200;

/// The id that opens an empty form.
pub const NEW: &str = "addnew";

/// The address of one record.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub id: String,
    pub handler: u32,
    pub table: String,
    pub parent: Option<String>,
    pub show_pages: bool,
    /// A settings page that has its own address.
    pub url: Option<String>,
}

impl Target {
    pub fn new(id: impl Into<String>, handler: u32, table: &str) -> Self {
        Self { id: id.into(), handler, table: table.into(), ..Self::default() }
    }

    pub fn under(mut self, parent: Option<&str>) -> Self {
        self.parent = parent.map(String::from);
        self
    }

    pub fn is_new(&self) -> bool {
        self.url.is_none() && matches!(self.id.as_str(), NEW | "0" | "")
    }

    pub fn path(&self) -> String {
        if let Some(u) = &self.url {
            let sep = if u.contains('?') { '&' } else { '?' };
            return format!("{u}{sep}checkcode={CHECKCODE}");
        }
        let mut p = format!("/adminLegacy/edit.php?id={}&handler={}&handlertable={}&checkcode={CHECKCODE}", self.id, self.handler, self.table);
        if self.show_pages {
            p.push_str("&showPages");
        }
        if let Some(parent) = &self.parent {
            p.push_str(&format!("&parent={parent}"));
        }
        p
    }
}

/// What to change.
#[derive(Debug, Clone, Default)]
pub struct Edit {
    pub set: Vec<(String, Val)>,
    pub append: Vec<(String, String)>,
    pub prepend: Vec<(String, String)>,
    pub files: Vec<(String, File)>,
    /// Fields that the form shows with a wrong value. A field from this list is not
    /// sent, then the store keeps its own value.
    pub hold: Vec<String>,
    /// Fields that show a new value only in another place. No check after the save.
    pub blind: Vec<String>,
    /// Send names that are not on the form: rows that the script of the panel adds.
    pub allow_new: bool,
    pub allow_placeholder_loss: bool,
    /// Short names for the answer: `names[i18n][3][title]` → `title.ua`.
    pub names: Vec<(String, String)>,
}

impl Edit {
    pub fn set(&mut self, field: impl Into<String>, value: impl Into<Val>) -> &mut Self {
        self.set.push((field.into(), value.into()));
        self
    }

    /// Sets the field when the caller gave a value.
    pub fn maybe<V: Into<Val>>(&mut self, field: impl Into<String>, value: Option<V>) -> &mut Self {
        if let Some(v) = value {
            self.set(field, v);
        }
        self
    }

    /// Sets a field and gives it a short name for the answer.
    pub fn named(&mut self, name: impl Into<String>, field: impl Into<String>, value: impl Into<Val>) -> &mut Self {
        let field = field.into();
        self.names.push((field.clone(), name.into()));
        self.set(field, value)
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.append.is_empty() && self.prepend.is_empty() && self.files.is_empty()
    }

    fn name<'a>(&'a self, field: &'a str) -> &'a str {
        self.names.iter().find(|(f, _)| f == field).map_or(field, |(_, n)| n)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub field: String,
    /// None: the panel does not show the current value.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub unchanged: Vec<String>,
    /// Template words that the new text loses: field and words.
    pub lost: Vec<(String, Vec<String>)>,
    files: Vec<String>,
}

fn as_text(v: &Val) -> String {
    match v {
        Val::One(s) => s.clone(),
        Val::Many(l) => l.join(","),
    }
}

/// `\r\n` and `\n` are the same text: a form sends one of them, the store keeps the other.
fn same(a: &str, b: &str) -> bool {
    a == b || a.replace("\r\n", "\n").trim_end() == b.replace("\r\n", "\n").trim_end()
}

/// Compares the form with the wanted values and puts them into the form.
pub fn plan(form: &mut Form, edit: &Edit) -> Result<Plan> {
    let spliced: Vec<&String> = edit.append.iter().chain(&edit.prepend).map(|(n, _)| n).collect();
    if let Some((n, _)) = edit.set.iter().find(|(n, _)| spliced.contains(&n)) {
        return Err(bad_args(format!("«{}» is in `set` and in `append`/`prepend`. Use one of them", edit.name(n))));
    }
    let unknown: Vec<&str> = edit.set.iter().map(|(n, _)| n).chain(spliced.iter().copied()).filter(|n| !form.knows(n)).map(|n| n.as_str()).collect();
    if !unknown.is_empty() && !edit.allow_new {
        return Err(bad_args(format!("The form has no field {}", unknown.join(", "))).hint(near(form, unknown[0])));
    }
    let mut p = Plan { files: edit.files.iter().map(|(n, f)| format!("{} ← {} ({} bytes)", edit.name(n), f.filename, f.bytes.len())).collect(), ..Plan::default() };
    let mut want: Vec<(String, Val)> = edit.set.clone();
    for n in &spliced {
        if want.iter().any(|(w, _)| w == *n) {
            continue;
        }
        let Some(now) = form.show(n) else {
            return Err(bad_args(format!("The panel does not show the current value of «{}», so there is nothing to add to", edit.name(n))));
        };
        let part = |l: &[(String, String)]| l.iter().filter(|(f, _)| f == *n).map(|(_, t)| t.as_str()).collect::<String>();
        want.push(((*n).clone(), Val::One(format!("{}{now}{}", part(&edit.prepend), part(&edit.append)))));
    }
    for (n, v) in &want {
        let from = if form.knows(n) { form.show(n) } else { Some(String::new()) };
        // A checkbox takes 1, 0, true and false, so compare after the change.
        form.set(n, v);
        let to = form.show(n).unwrap_or_else(|| as_text(v));
        if from.as_deref().is_some_and(|f| same(f, &to)) {
            p.unchanged.push(edit.name(n).to_string());
            continue;
        }
        let lost = lost_words(from.as_deref().unwrap_or(""), &to);
        if !lost.is_empty() {
            p.lost.push((edit.name(n).to_string(), lost));
        }
        p.changes.push(Change { field: n.clone(), from, to });
    }
    let sets = |n: &str| edit.set.iter().any(|(f, _)| f == n);
    form.drop_field(|n| edit.hold.iter().any(|h| h == n) && !sets(n));
    Ok(p)
}

/// Fields with a similar name, for the hint.
fn near(form: &Form, name: &str) -> String {
    let word: String = name.rsplit(['[', ']']).find(|s| !s.is_empty()).unwrap_or(name).to_lowercase();
    let all = form.names();
    let mut like: Vec<&str> = all.iter().copied().filter(|n| n.to_lowercase().contains(&word)).take(12).collect();
    if like.is_empty() {
        like = all.into_iter().filter(|n| n.starts_with("names[")).take(12).collect();
    }
    format!("Similar fields: {}. horoshop_admin_record_get shows all of them", like.join(", "))
}

/// The words `{PRICE}`, `{title}` that the store replaces when it shows the page.
pub fn template_words(s: &str) -> Vec<String> {
    const LOWER: &[&str] = &[
        "title", "site", "parent", "article", "article_for_display", "mod_title", "short_description", "brand", "color", "currency", "price", "price_old",
        "price_min", "quantity", "volume", "phone_number", "pageNumber", "pagesCount", "gallery.count", "gallery.sortorder",
    ];
    let mut out: Vec<String> = Vec::new();
    for part in s.split('{').skip(1) {
        let Some((word, _)) = part.split_once('}') else { continue };
        let upper = word.starts_with(|c: char| c.is_ascii_uppercase()) && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        let w = format!("{{{word}}}");
        if (upper || LOWER.contains(&word)) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

fn lost_words(from: &str, to: &str) -> Vec<String> {
    let kept = template_words(to);
    template_words(from).into_iter().filter(|w| !kept.contains(w)).collect()
}

/// A long text as its start, its end and its hash.
pub fn brief(s: &str) -> Value {
    if s.chars().count() <= LONG {
        return json!(s);
    }
    let hash: String = Sha256::digest(s.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
    json!({ "text": short(s, LONG), "length": s.chars().count(), "sha256": hash })
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.files.is_empty()
    }

    fn changes_json(&self, edit: &Edit) -> Vec<Value> {
        self.changes
            .iter()
            .map(|c| json!({ "field": edit.name(&c.field), "from": c.from.as_deref().map_or(json!(null), brief), "to": brief(&c.to) }))
            .collect()
    }

    /// The answer of a dry run.
    pub fn preview(&self, edit: &Edit) -> Value {
        let mut out = json!({ "dryRun": true, "changes": self.changes_json(edit) });
        if !self.files.is_empty() {
            out["files"] = json!(self.files);
        }
        if !self.unchanged.is_empty() {
            out["unchanged"] = json!(self.unchanged);
        }
        if !self.lost.is_empty() {
            out["warning"] = json!(lost_text(&self.lost));
        }
        if self.is_empty() {
            out["note"] = json!("Nothing to change");
        }
        out
    }
}

fn lost_text(lost: &[(String, Vec<String>)]) -> String {
    let list: Vec<String> = lost.iter().map(|(f, w)| format!("{f} loses {}", w.join(", "))).collect();
    format!("{}. The store replaces these words with a real value. Keep them, or pass allowPlaceholderLoss:true", list.join("; "))
}

impl Admin {
    pub async fn form(&self, t: &Target) -> Result<Form> {
        let path = t.path();
        let page = self.page(path.clone()).await.map_err(|e| {
            if e.kind == Kind::NotFound && t.url.is_none() {
                not_found(format!("There is no record {} in the section {}", t.id, t.handler)).hint("horoshop_admin_list shows the ids")
            } else {
                e
            }
        })?;
        let mut f = Form::parse(&page)?;
        f.url = path;
        Ok(f)
    }

    /// Opens the editor: a deleted or an unknown record answers 503.
    pub async fn exists(&self, t: &Target) -> Result<bool> {
        match self.form(t).await {
            Ok(_) => Ok(true),
            Err(e) if matches!(e.kind, Kind::NotFound | Kind::UnexpectedPage) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Sends the form. Gives the address where the panel goes after the save.
    pub async fn submit(&self, form: &Form, files: &[(String, File)]) -> Result<Option<String>> {
        let r = self.send(Req::post_multipart(form.save_path(), form.multipart(files))).await?;
        if (300..400).contains(&r.status) || r.ok() {
            return Ok(r.location().map(String::from));
        }
        Err(rejected(format!("The panel did not save the record: HTTP {}", r.status)).hint("A required field is empty or has a wrong value. Read the record and check the fields"))
    }

    /// Changes one record. A dry run gives the plan and sends nothing.
    pub async fn edit(&self, t: &Target, edit: &Edit, dry: bool) -> Result<Value> {
        let form = self.form(t).await?;
        Ok(self.apply(t, form, edit, dry).await?.0)
    }

    /// The same for a form that the caller has read already. Gives the form as
    /// the store has it after the call.
    pub async fn apply(&self, t: &Target, mut form: Form, edit: &Edit, dry: bool) -> Result<(Value, Form)> {
        let plan = plan(&mut form, edit)?;
        if dry || plan.is_empty() {
            let mut out = plan.preview(edit);
            out["dryRun"] = json!(dry);
            return Ok((out, form));
        }
        if !plan.lost.is_empty() && !edit.allow_placeholder_loss {
            return Err(needs_confirm(lost_text(&plan.lost)));
        }
        self.submit(&form, &edit.files).await?;
        let after = self.form(t).await?;
        Ok((report(&plan, edit, &after)?, after))
    }
}

/// Compares the second read with the plan.
pub fn report(plan: &Plan, edit: &Edit, after: &Form) -> Result<Value> {
    let (mut done, mut failed, mut blind) = (Vec::new(), Vec::new(), Vec::new());
    for c in &plan.changes {
        let name = edit.name(&c.field).to_string();
        let now = after.show(&c.field);
        match now {
            _ if edit.blind.contains(&c.field) => blind.push(name),
            None => blind.push(name),
            // «NEW» is the mark of a row that the store numbers itself.
            Some(v) if same(&v, &c.to) || (c.to == "NEW" && !v.is_empty()) => done.push(name),
            Some(v) => failed.push(json!({ "field": name, "expected": brief(&c.to), "actual": brief(&v) })),
        }
    }
    if !failed.is_empty() {
        let mut d = Map::new();
        d.insert("failed".into(), json!(failed));
        d.insert("saved".into(), json!(done));
        return Err(Error::new(Kind::NotSaved, format!("The panel accepted the form but did not keep {} of {} fields", failed.len(), plan.changes.len()))
            .hint("The value is not allowed for this field, or another field must change together with it")
            .details(Value::Object(d)));
    }
    let mut out = json!({ "saved": true, "changes": plan.changes_json(edit) });
    if !plan.files.is_empty() {
        out["files"] = json!(plan.files);
    }
    if !plan.unchanged.is_empty() {
        out["unchanged"] = json!(plan.unchanged);
    }
    if !blind.is_empty() {
        out["notVisible"] = json!({ "fields": blind, "why": "The panel does not show the stored value of these fields. Check them in another way" });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<form name=editDoc action=/adminLegacy/save.php><input name=id value=5>
        <input name="names[t]" value="Знижка {DISCOUNT_PERCENT}%"><textarea name="names[text]">Один</textarea>
        <input type=hidden name="names[on]" value=0><input type=checkbox name="names[on]" value=1>
        <select name="names[parent]"><option value=1>A</select><select name="names[presence]"><option value=1 selected>x<option value=9>y</select></form>"#;

    fn run(edit: &Edit) -> Result<(Form, Plan)> {
        let mut f = Form::parse(PAGE).unwrap();
        plan(&mut f, edit).map(|p| (f, p))
    }

    #[test]
    fn a_plan_shows_only_real_changes() {
        let mut e = Edit::default();
        e.named("on", "names[on]", true).set("names[text]", "Один");
        e.append.push(("names[t]".into(), " сьогодні".into()));
        let (f, p) = run(&e).unwrap();
        assert_eq!(p.changes.len(), 2);
        assert_eq!(p.changes[0], Change { field: "names[on]".into(), from: Some("0".into()), to: "1".into() });
        assert_eq!(f.get("names[t]"), Some("Знижка {DISCOUNT_PERCENT}% сьогодні"));
        assert_eq!(p.unchanged, ["names[text]"]);
        assert!(p.lost.is_empty());
        assert_eq!(p.preview(&e)["changes"][0]["field"], "on");
    }

    #[test]
    fn a_lost_template_word_is_seen() {
        let mut e = Edit::default();
        e.set("names[t]", "Знижка 20%");
        let (_, p) = run(&e).unwrap();
        assert_eq!(p.lost, [("names[t]".to_string(), vec!["{DISCOUNT_PERCENT}".to_string()])]);
        assert_eq!(template_words("{title} {foo} {A_1} {x"), ["{title}", "{A_1}"]);
    }

    #[test]
    fn typos_and_double_orders_are_errors() {
        let mut e = Edit::default();
        e.set("names[txt]", "1");
        assert!(run(&e).unwrap_err().hint.unwrap().contains("names[t]"));
        let mut e = Edit::default();
        e.set("names[t]", "1").append.push(("names[t]".into(), "2".into()));
        assert!(run(&e).is_err());
    }

    #[test]
    fn a_held_field_stays_out_of_the_request() {
        let mut e = Edit { hold: vec!["names[presence]".into()], ..Edit::default() };
        e.set("names[text]", "Два");
        assert!(!run(&e).unwrap().0.pairs().iter().any(|(n, _)| n == "names[presence]"));
        e.set("names[presence]", "9");
        assert!(run(&e).unwrap().0.pairs().iter().any(|(n, v)| n == "names[presence]" && v == "9"));
    }

    #[test]
    fn the_second_read_decides() {
        let mut e = Edit::default();
        e.set("names[text]", "Два").set("names[parent]", "1");
        let (_, p) = run(&e).unwrap();
        let ok = Form::parse(&PAGE.replace("Один", "Два")).unwrap();
        let r = report(&p, &e, &ok).unwrap();
        assert_eq!(r["notVisible"]["fields"][0], "names[parent]");
        let err = report(&p, &e, &Form::parse(PAGE).unwrap()).unwrap_err();
        assert_eq!(err.kind, Kind::NotSaved);
        assert_eq!(err.details.unwrap()["failed"][0]["actual"], "Один");
    }
}
