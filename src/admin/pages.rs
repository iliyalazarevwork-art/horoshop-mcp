//! The tree of pages and categories.

use super::session::Admin;
use crate::error::{Result, bad_args, not_found, unexpected};
use crate::net::Req;
use crate::schema::text_of;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub parent: String,
    /// «Каталог / Одяг / Футболки», without the home page.
    pub path: String,
    /// Buyers do not see it.
    pub hidden: bool,
}

pub fn flatten(root: &Value) -> Vec<Page> {
    fn walk(v: &Value, parent: &str, path: &str, out: &mut Vec<Page>) {
        let (id, title) = (text_of(&v["id"]), v["label"].as_str().unwrap_or("").trim().to_string());
        // The home page is above everything and says nothing in a path.
        let path = match (parent, path) {
            ("0", _) => String::new(),
            (_, "") => title.clone(),
            _ => format!("{path} / {title}"),
        };
        out.push(Page { id: id.clone(), title, parent: parent.into(), path: path.clone(), hidden: v["isDisabled"].as_bool().unwrap_or(false) });
        for child in v["children"].as_array().into_iter().flatten() {
            walk(child, &id, &path, out);
        }
    }
    let mut out = Vec::new();
    match root {
        Value::Array(a) => a.iter().for_each(|v| walk(v, "0", "", &mut out)),
        v if v.is_object() => walk(v, "0", "", &mut out),
        _ => {}
    }
    out
}

/// Finds one page by its id, its title, or the end of its path.
pub fn find<'a>(pages: &'a [Page], key: &str) -> Result<&'a Page> {
    let k = key.trim();
    if let Some(p) = pages.iter().find(|p| p.id == k) {
        return Ok(p);
    }
    let parts = |s: &str| s.split(['/', '\\']).map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
    let want = parts(k);
    let found: Vec<&Page> = pages.iter().filter(|p| !want.is_empty() && parts(&p.path).ends_with(&want)).collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(not_found(format!("There is no page «{key}»")).hint("horoshop_pages_export or horoshop_admin_list with entity pages shows the pages")),
        many => Err(bad_args(format!("«{key}» can be {} pages", many.len()))
            .hint(format!("Use the id: {}", many.iter().take(10).map(|p| format!("{} ({})", p.id, p.path)).collect::<Vec<_>>().join(", ")))),
    }
}

impl Admin {
    /// Every page of the store, also the hidden ones. One request.
    pub async fn pages(&self) -> Result<Vec<Page>> {
        let list = flatten(&self.core(Req::get_json("/core-api/admin/old-core/pages")).await?);
        if list.is_empty() { Err(unexpected("The panel gave no pages")) } else { Ok(list) }
    }

    pub async fn page_by(&self, key: &str) -> Result<Page> {
        find(&self.pages().await?, key).cloned()
    }
}

pub fn to_json(p: &Page) -> Value {
    let mut v = json!({ "id": p.id, "title": p.title, "parent": p.parent, "path": p.path });
    if p.hidden {
        v["hidden"] = json!(true);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_by_its_path() {
        let tree = json!({"id":"1","label":"Головна","isDisabled":false,"children":[
            {"id":"97","label":"Каталог","isDisabled":true,"children":[{"id":"5","label":"Одяг","children":[{"id":"6","label":"Нове"}]},{"id":"7","label":"Взуття","children":[{"id":"8","label":"Нове"}]}]}]});
        let p = flatten(&tree);
        assert_eq!(p.len(), 6);
        assert_eq!((p[3].path.as_str(), p[3].parent.as_str()), ("Каталог / Одяг / Нове", "5"));
        assert!(p[1].hidden && !p[2].hidden);
        assert_eq!(find(&p, "8").unwrap().id, "8");
        assert_eq!(find(&p, "одяг/нове").unwrap().id, "6");
        assert!(find(&p, "Нове").unwrap_err().hint.unwrap().contains("6 (Каталог / Одяг / Нове)"));
        assert!(find(&p, "Кава").is_err());
    }
}
