//! An editor form of the admin panel: read it, change some fields, send it back.
//!
//! `save.php` clears every field that is missing in the request. So a change
//! always sends the whole form again, exactly as a browser does it.

use crate::error::{Result, unexpected};
use crate::html::{self, Tag};
use crate::net::{File, Multipart};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Plain,
    Hidden,
    /// A checkbox or a radio button that is on.
    Checked,
    /// A select where the server did not mark the current option. The real value is
    /// not on the page: the script of the panel repairs it later. A browser would
    /// send the first option here, and that detaches pages from the tree. This
    /// server does not send the field, then the store keeps its value.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: String,
    pub kind: FieldKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct Select {
    pub name: String,
    pub options: Vec<Choice>,
}

#[derive(Debug, Clone)]
pub struct Check {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Default)]
pub struct Form {
    pub action: String,
    /// The address of the page with this form.
    pub url: String,
    /// What a browser sends, in the order of the page.
    pub fields: Vec<Field>,
    pub selects: Vec<Select>,
    pub checks: Vec<Check>,
    pub files: Vec<String>,
    /// Names of the disabled inputs. A browser does not send them.
    pub disabled: Vec<String>,
}

/// A new value for one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Val {
    One(String),
    /// Several values with the same name, for `names[filters][]`.
    Many(Vec<String>),
}

impl From<&str> for Val {
    fn from(s: &str) -> Self {
        Val::One(s.to_string())
    }
}
impl From<String> for Val {
    fn from(s: String) -> Self {
        Val::One(s)
    }
}
impl From<bool> for Val {
    fn from(b: bool) -> Self {
        Val::One(if b { "1" } else { "0" }.into())
    }
}

impl Form {
    /// Reads the editor form. The editor of the panel is always `name=editDoc`;
    /// a page without it gives its first form with fields.
    pub fn parse(page: &str) -> Result<Form> {
        let forms: Vec<Tag> = html::tags(page).filter(|t| t.opens("form")).collect();
        let named = forms.iter().find(|t| t.raw_attr("name").is_some_and(|n| n.eq_ignore_ascii_case("editDoc")));
        if let Some(t) = named {
            return Ok(Self::at(page, t));
        }
        let first = forms.iter().map(|t| Self::at(page, t)).find(|f| !f.fields.is_empty());
        first.ok_or_else(|| {
            unexpected("The page has no editor form").hint("The record does not exist, or the session is not valid. Check the id with horoshop_admin_list")
        })
    }

    /// Reads the form with this id or this name.
    pub fn named(page: &str, key: &str) -> Option<Form> {
        html::tags(page).find(|t| t.opens("form") && (t.raw_attr("id") == Some(key) || t.raw_attr("name") == Some(key))).map(|t| Self::at(page, &t))
    }

    fn at(page: &str, open: &Tag) -> Form {
        let mut f = Form { action: open.attr("action").unwrap_or_default().into_owned(), ..Form::default() };
        f.collect(html::inner(page, open));
        f
    }

    /// Reads the fields of a page part without a form tag.
    pub fn fragment(part: &str) -> Form {
        let mut f = Form::default();
        f.collect(part);
        f
    }

    fn collect(&mut self, src: &str) {
        for t in html::tags(src) {
            if t.close {
                continue;
            }
            let Some(name) = t.attr("name").filter(|n| !n.is_empty()).map(|n| n.into_owned()) else { continue };
            let disabled = t.has("disabled");
            if t.is("input") {
                self.input(&t, name, disabled);
            } else if t.is("textarea") {
                let raw = html::inner(src, &t);
                // The first line break after the tag belongs to the markup.
                let raw = raw.strip_prefix("\r\n").or_else(|| raw.strip_prefix('\n')).unwrap_or(raw);
                self.push(name, html::decode(raw).into_owned(), FieldKind::Plain, disabled);
            } else if t.is("select") {
                let body = html::inner(src, &t);
                self.select(&t, name, body, disabled);
            }
        }
    }

    fn push(&mut self, name: String, value: String, kind: FieldKind, disabled: bool) {
        if disabled {
            self.disabled.push(name);
        } else {
            self.fields.push(Field { name, value, kind });
        }
    }

    fn input(&mut self, t: &Tag, name: String, disabled: bool) {
        let kind = t.attr("type").unwrap_or_default().to_ascii_lowercase();
        let value = t.attr("value").map(|v| v.into_owned());
        match kind.as_str() {
            "file" => {
                if !self.files.contains(&name) {
                    self.files.push(name);
                }
            }
            "button" | "reset" | "image" => {}
            "checkbox" | "radio" => {
                let value = value.unwrap_or_else(|| "on".into());
                let on = t.has("checked");
                self.checks.push(Check { name: name.clone(), value: value.clone() });
                if on {
                    self.push(name, value, FieldKind::Checked, disabled);
                }
            }
            "hidden" => self.push(name, value.unwrap_or_default(), FieldKind::Hidden, disabled),
            _ => self.push(name, value.unwrap_or_default(), FieldKind::Plain, disabled),
        }
    }

    fn select(&mut self, t: &Tag, name: String, body: &str, disabled: bool) {
        let options = options(body);
        let multiple = t.has("multiple");
        let on: Vec<String> = options.iter().filter(|o| o.selected).map(|o| o.value.clone()).collect();
        self.selects.push(Select { name: name.clone(), options });
        if multiple {
            for v in on {
                self.push(name.clone(), v, FieldKind::Plain, disabled);
            }
        } else {
            match on.last() {
                Some(v) => self.push(name, v.clone(), FieldKind::Plain, disabled),
                None => self.push(name, String::new(), FieldKind::Unknown, disabled),
            }
        }
    }

    /// The value that the server gets for this name. When a name repeats, PHP takes
    /// the last one: that is how a hidden 0 and a checkbox 1 work together.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields.iter().rev().find(|f| f.name == name && f.kind != FieldKind::Unknown).map(|f| f.value.as_str())
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.fields.iter().filter(|f| f.name == name && f.kind != FieldKind::Unknown).map(|f| f.value.as_str()).collect()
    }

    /// True when the form knows this name in any role.
    pub fn knows(&self, name: &str) -> bool {
        self.fields.iter().any(|f| f.name == name)
            || self.checks.iter().any(|c| c.name == name)
            || self.selects.iter().any(|s| s.name == name)
            || self.files.iter().any(|f| f == name)
            || self.disabled.iter().any(|d| d == name)
    }

    pub fn is_unknown(&self, name: &str) -> bool {
        self.get(name).is_none() && self.fields.iter().any(|f| f.name == name && f.kind == FieldKind::Unknown)
    }

    pub fn is_check(&self, name: &str) -> bool {
        self.checks.iter().any(|c| c.name == name)
    }

    /// The lists where nothing is chosen, with their first choices. A browser sends the first
    /// choice of such a list. This program does not guess, so the store can refuse a new record.
    pub fn unchosen(&self) -> Vec<String> {
        const SHOWN: usize = 6;
        let open = self.selects.iter().filter(|s| self.is_unknown(&s.name));
        open.map(|s| {
            let some: Vec<String> = s.options.iter().take(SHOWN).map(|o| format!("{} «{}»", o.value, o.label)).collect();
            format!("{} ({}{})", s.name, some.join(", "), if s.options.len() > SHOWN { ", …" } else { "" })
        })
        .collect()
    }

    pub fn select_of(&self, name: &str) -> Option<&Select> {
        self.selects.iter().find(|s| s.name == name)
    }

    /// The label of the option that is selected now.
    pub fn label(&self, name: &str) -> Option<&str> {
        self.select_of(name)?.options.iter().rfind(|o| o.selected).map(|o| o.label.as_str())
    }

    /// Every name one time, in the order of the page.
    pub fn names(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::with_capacity(self.fields.len());
        let mut seen = std::collections::HashSet::new();
        let all = self.fields.iter().map(|f| f.name.as_str()).chain(self.checks.iter().map(|c| c.name.as_str()));
        for n in all.chain(self.selects.iter().map(|s| s.name.as_str())) {
            if seen.insert(n) {
                out.push(n);
            }
        }
        out
    }

    /// The current value as text, for a «was → will be» plan.
    pub fn show(&self, name: &str) -> Option<String> {
        if name.ends_with("[]") {
            return Some(self.all(name).join(","));
        }
        if self.is_unknown(name) {
            return None;
        }
        if let Some(v) = self.get(name) {
            return Some(v.to_string());
        }
        // A checkbox that is off sends nothing.
        self.is_check(name).then(|| "0".to_string())
    }

    pub fn set(&mut self, name: &str, value: &Val) {
        match value {
            Val::One(v) => self.set_one(name, v),
            Val::Many(list) => {
                let at = self.fields.iter().position(|f| f.name == name).unwrap_or(self.fields.len());
                self.fields.retain(|f| f.name != name);
                let at = at.min(self.fields.len());
                for (i, v) in list.iter().enumerate() {
                    self.fields.insert(at + i, Field { name: name.into(), value: v.clone(), kind: FieldKind::Plain });
                }
            }
        }
    }

    fn set_one(&mut self, name: &str, value: &str) {
        let boxes: Vec<&Check> = self.checks.iter().filter(|c| c.name == name).collect();
        if !boxes.is_empty() {
            let single = boxes.len() == 1;
            let wanted = boxes.iter().find(|c| c.value == value || (single && matches!(value, "1" | "true" | "on"))).map(|c| c.value.clone());
            // «Off» is the absence of the box. A pair with a hidden field sends its 0.
            self.fields.retain(|f| !(f.name == name && f.kind == FieldKind::Checked));
            if let Some(v) = wanted {
                let at = self.fields.iter().rposition(|f| f.name == name).map_or(self.fields.len(), |i| i + 1);
                self.fields.insert(at, Field { name: name.into(), value: v, kind: FieldKind::Checked });
            }
            return;
        }
        let first = self.fields.iter().position(|f| f.name == name);
        match first {
            Some(i) => {
                self.fields[i].value = value.to_string();
                if self.fields[i].kind == FieldKind::Unknown {
                    self.fields[i].kind = FieldKind::Plain;
                }
                let mut k = 0;
                self.fields.retain(|f| {
                    let keep = f.name != name || k == i;
                    k += 1;
                    keep
                });
            }
            None => self.fields.push(Field { name: name.into(), value: value.into(), kind: FieldKind::Plain }),
        }
    }

    /// Removes a field from the request.
    pub fn drop_field(&mut self, pred: impl Fn(&str) -> bool) {
        self.fields.retain(|f| !pred(&f.name));
    }

    fn sent(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields.iter().filter(|f| f.kind != FieldKind::Unknown).map(|f| (f.name.as_str(), f.value.as_str()))
    }

    /// The multipart body of `save.php`. Each file input without a new file gets the
    /// empty part that a browser sends.
    pub fn multipart(&self, files: &[(String, File)]) -> Multipart {
        let mut m = Multipart::new();
        for (n, v) in self.sent() {
            m.text(n, v);
        }
        for name in &self.files {
            if !files.iter().any(|(n, _)| n == name) {
                m.empty_file(name);
            }
        }
        for (n, f) in files {
            m.file(n, f);
        }
        m
    }

    pub fn pairs(&self) -> Vec<(String, String)> {
        self.sent().map(|(n, v)| (n.to_string(), v.to_string())).collect()
    }

    pub fn save_path(&self) -> &str {
        if self.action.is_empty() { "/adminLegacy/save.php" } else { &self.action }
    }
}

/// The options of a select body.
pub fn options(body: &str) -> Vec<Choice> {
    let tags: Vec<Tag> = html::tags(body).collect();
    let mut out = Vec::new();
    for (i, t) in tags.iter().enumerate().filter(|(_, t)| t.opens("option")) {
        // `</option>` is optional in HTML, so the text ends at the next tag.
        let end = tags.get(i + 1).map_or(body.len(), |n| n.start);
        let label = html::text(&body[t.end..end]);
        let value = t.attr("value").map_or_else(|| label.clone(), |v| v.into_owned());
        out.push(Choice { value, label, selected: t.has("selected") });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"
      <form id=switch_view_type><input name=mod_viewtype value=1></form>
      <table><tr><td><form name='editDoc' action=/adminLegacy/save.php method=post enctype='multipart/form-data'>
      <input type=hidden name=id value=12><input type="hidden" name="names[on]" value="0">
      <input type=checkbox name="names[on]" value="1" checked>
      <input type=hidden name="names[off]" value=0><input type=checkbox name="names[off]" value=1>
      <textarea name="names[i18n][3][text]">
&lt;p&gt;<form>Кава &amp;amp; чай</textarea>
      <select name="names[parent]"><option value=0>[виберіть]</option><option value=5>Кава</option></select>
      <select name="names[handler]"><option value=1>A</option><option selected value=2>B</select>
      <select multiple name="names[filters][]"><option value=1 selected>1<option value=2>2<option value=3 selected>3</select>
      <input type=file name="extra[image][file]"><input type=button name=go value=Go>
      <input type=radio name=r value=a><input type=radio name=r value=b checked>
      <input name=locked value=7 disabled>
      </td></tr></form><input name=outside value=1>"#;

    fn form() -> Form {
        Form::parse(PAGE).unwrap()
    }

    #[test]
    fn reads_the_editor_form_and_not_the_first_one() {
        let f = form();
        assert_eq!(f.save_path(), "/adminLegacy/save.php");
        assert_eq!(f.get("id"), Some("12"));
        assert_eq!(f.get("names[i18n][3][text]"), Some("<p><form>Кава &amp; чай"));
        assert_eq!(f.get("names[handler]"), Some("2"));
        assert_eq!(f.label("names[handler]"), Some("B"));
        assert_eq!(f.all("names[filters][]"), ["1", "3"]);
        assert_eq!(f.get("r"), Some("b"));
        assert_eq!(f.files, ["extra[image][file]"]);
        assert!(!f.knows("outside") && !f.knows("go") && !f.knows("mod_viewtype"));
        assert_eq!(f.disabled, ["locked"]);
    }

    #[test]
    fn a_hidden_and_a_checkbox_work_as_one_value() {
        let mut f = form();
        assert_eq!((f.show("names[on]").as_deref(), f.show("names[off]").as_deref()), (Some("1"), Some("0")));
        f.set("names[on]", &Val::from(false));
        f.set("names[off]", &Val::from(true));
        assert_eq!((f.get("names[on]"), f.get("names[off]")), (Some("0"), Some("1")));
        assert_eq!(f.all("names[off]"), ["0", "1"]);
        f.set("r", &Val::from("a"));
        assert_eq!(f.all("r"), ["a"]);
    }

    #[test]
    fn a_refused_record_names_the_lists_without_a_choice() {
        let mut f = Form::parse(PAGE).unwrap();
        assert_eq!(f.unchosen(), ["names[parent] (0 «[виберіть]», 5 «Кава»)"]);
        f.set("names[parent]", &Val::One("5".into()));
        assert!(f.unchosen().is_empty());
    }

    #[test]
    fn a_select_without_a_current_option_is_not_sent() {
        let mut f = form();
        assert!(f.is_unknown("names[parent]"));
        assert_eq!(f.show("names[parent]"), None);
        assert!(!f.pairs().iter().any(|(n, _)| n == "names[parent]"));
        f.set("names[parent]", &Val::from("5"));
        assert!(f.pairs().contains(&("names[parent]".into(), "5".into())));
    }

    #[test]
    fn many_values_replace_the_old_ones_in_place() {
        let mut f = form();
        f.set("names[filters][]", &Val::Many(vec!["7".into(), "8".into()]));
        assert_eq!(f.all("names[filters][]"), ["7", "8"]);
        f.set("names[new][]", &Val::Many(vec!["9".into()]));
        assert_eq!(f.pairs().last().unwrap().1, "9");
    }

    #[test]
    fn the_body_has_every_field_and_an_empty_file() {
        let (_, body) = form().multipart(&[]).finish();
        let s = String::from_utf8(body).unwrap();
        assert!(s.contains("name=\"names[i18n][3][text]\"\r\n\r\n<p><form>Кава &amp; чай\r\n"));
        assert!(s.contains("name=\"extra[image][file]\"; filename=\"\""));
        assert!(!s.contains("locked"));
    }

    #[test]
    fn a_page_without_a_form_is_an_error() {
        assert!(Form::parse("<html>503</html>").is_err());
    }
}
