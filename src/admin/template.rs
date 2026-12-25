//! Product templates: which characteristics a category has.

use super::edit::Target;
use super::session::{Admin, CHECKCODE};
use crate::error::Result;
use crate::html;
use crate::memo::TEN_MINUTES;
use crate::net::body::query_encode;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub id: String,
    pub title: String,
    /// The key in `characteristics` of the public API.
    pub name: String,
    pub kind: String,
    /// The dictionary of a field with a list of values.
    pub book: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: String,
    /// The fields belong to a variant (size, volume), not to the whole product. The
    /// public API has them next to `price`, not inside `characteristics`.
    pub variant: bool,
    pub fields: Vec<Field>,
}

/// The editor of a template draws each field as `li#listItem_<id>` inside `li#groupItem_<id>`.
pub fn parse(page: &str) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for t in html::tags(page).filter(|t| t.opens("li")) {
        let Some(id) = t.attr("id") else { continue };
        if let Some(g) = id.strip_prefix("groupItem_") {
            let body = html::inner(page, &t);
            let first = |tag: &str| html::tags(body).find(|b| b.opens(tag)).map(|b| html::text(html::inner(body, &b))).unwrap_or_default();
            // «(Модифікації)» or «(Основна)» in the language of the panel.
            let variant = first("i").to_lowercase().contains("одиф");
            out.push(Group { id: g.into(), title: first("b"), variant, fields: Vec::new() });
        } else if let (Some(f), Some(group)) = (id.strip_prefix("listItem_"), out.last_mut()) {
            let body = html::inner(page, &t);
            let cells: Vec<String> = html::tags(body).filter(|c| c.opens("td")).map(|c| html::text(html::inner(body, &c))).collect();
            let cell = |i: usize| cells.get(i).cloned().unwrap_or_default();
            // «Вибір зі списку (Довідник: Одяг: Розмір)»
            let (kind, rest) = cell(3).split_once('(').map(|(a, b)| (a.trim().to_string(), b.to_string())).unwrap_or((cell(3), String::new()));
            let book = rest.split_once(':').map(|(_, b)| b.trim().trim_end_matches(')').trim().to_string()).filter(|b| !b.is_empty());
            group.fields.push(Field { id: f.into(), title: cell(1), name: cell(2), kind, book });
        }
    }
    out
}

pub fn to_json(groups: &[Group]) -> Value {
    let field = |f: &Field| {
        let mut v = json!({ "id": f.id, "title": f.title, "name": f.name, "type": f.kind });
        if let Some(b) = &f.book {
            v["dictionary"] = json!(b);
        }
        v
    };
    json!(
        groups
            .iter()
            .map(|g| json!({ "id": g.id, "title": g.title, "ofVariant": g.variant, "fields": g.fields.iter().map(field).collect::<Vec<_>>() }))
            .collect::<Vec<_>>()
    )
}

impl Admin {
    pub async fn template(&self, id: &str) -> Result<Vec<Group>> {
        Ok(parse(&self.page(format!("/adminLegacy/forms/handlers.php?edit={}&checkcode={CHECKCODE}", query_encode(id))).await?))
    }

    /// The template of a category: its id and its title. Kept for ten minutes.
    pub async fn template_of(&self, category: &str) -> Result<Option<(String, String)>> {
        let key = format!("category-template-{category}");
        let ask = async {
            let mut t = Target::new(category, 4, "pages");
            t.show_pages = true;
            let f = self.form(&t).await?;
            Ok(json!([f.get("names[handler]"), f.label("names[handler]")]))
        };
        let v = self.memo.fact(&key, TEN_MINUTES, ask).await?;
        Ok(v[0].as_str().filter(|s| *s != "0").map(|s| (s.to_string(), v[1].as_str().unwrap_or("").to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_fields_with_a_dictionary() {
        let page = "<ul><li id='groupItem_7'><table><tr><td><a></a></td><td colspan='2'><b>Характеристики</b> <i>(Основна)</i></td></tr></table>
            <ul id='sort-list7'><li id='listItem_31'><table><tr><td></td><td>Розмір</td><td>rozmir</td><td>Вибір зі списку <i>(<u>Довідник</u>: Одяг: Розмір)</i></td></tr></table></li>
            <li id='listItem_32'><table><tr><td></td><td>Вага</td><td>vaga</td><td>Рядок</td></tr></table></li></ul></li>
            <li id='groupItem_8'><b>Розміри</b> <i>(Модифікації)</i></li></ul>";
        let g = parse(page);
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].id.as_str(), g[0].title.as_str(), g[0].fields.len()), ("7", "Характеристики", 2));
        assert_eq!(
            g[0].fields[0],
            Field {
                id: "31".into(), title: "Розмір".into(), name: "rozmir".into(), kind: "Вибір зі списку".into(), book: Some("Одяг: Розмір".into())
            }
        );
        assert_eq!((g[0].fields[1].kind.as_str(), &g[0].fields[1].book), ("Рядок", &None));
        assert!(!g[0].variant && g[1].variant);
    }
}
