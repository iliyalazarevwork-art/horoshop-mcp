//! Dictionaries («books»): the lists of values behind the select fields of products.

use super::form::Form;
use super::list::Query;
use super::session::{Admin, CHECKCODE};
use crate::error::{Error, Kind, Result, not_found, rejected, unexpected};
use crate::html;
use crate::net::Req;
use crate::net::body::query_encode;
use serde_json::Value;

/// The list of dictionaries in the panel.
const BOOKS: u32 = 207;
const TEMPLATES: u32 = 1;
const SAVER: &str = "/adminLegacy/savers/books.php";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub id: String,
    pub name: String,
    /// `book_370`: the way a template field points at this dictionary.
    pub table: String,
}

impl Book {
    /// The platform made it, its table has a word instead of the number.
    pub fn system(&self) -> bool {
        self.table != format!("book_{}", self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookValue {
    pub id: String,
    /// In the main language.
    pub title: String,
    /// False when products use the value: the panel has no trash icon for it.
    pub deletable: bool,
}

fn book_of(id: &str, cells: &[String]) -> Book {
    let table = cells.iter().find(|c| c.starts_with("book_")).cloned().unwrap_or_default();
    let name = cells.iter().find(|c| !c.is_empty() && **c != table && *c != id).cloned().unwrap_or_default();
    Book { id: id.to_string(), name, table }
}

/// Each value is a `tr#bookRow_n`. The tags of these rows close in a wrong order,
/// so a row is the text up to the next row.
pub fn parse_values(page: &str) -> Vec<BookValue> {
    let starts: Vec<usize> =
        html::tags(page).filter(|t| t.opens("tr") && t.raw_attr("id").is_some_and(|i| i.starts_with("bookRow_"))).map(|t| t.start).collect();
    starts
        .iter()
        .enumerate()
        .filter_map(|(n, &from)| {
            let to = starts.get(n + 1).copied().unwrap_or_else(|| page[from..].find("</table>").map_or(page.len(), |i| from + i));
            let row = &page[from..to];
            let id = html::tags(row).find(|t| t.opens("input") && t.raw_attr("name").is_some_and(|x| x.ends_with("[id]")))?.attr("value")?.into_owned();
            let title = html::tags(row).find(|t| t.opens("div") && t.has_class("title")).map(|t| html::text(html::inner(row, &t))).unwrap_or_default();
            let deletable = html::tags(row).any(|t| t.opens("a") && t.has_class("control_del"));
            Some(BookValue { id, title, deletable })
        })
        .collect()
}

/// The words of a refused check: `{selectors: [{html}]}` or `{error_message}`.
fn refusal(response: &Value) -> Option<String> {
    let words: Vec<String> = response["selectors"].as_array().into_iter().flatten().filter_map(|s| s["html"].as_str()).map(html::text).collect();
    if words.is_empty() { response["error_message"].as_str().map(html::text) } else { Some(words.join("; ")) }
}

impl Admin {
    pub async fn books(&self) -> Result<Vec<Book>> {
        Ok(self.list(&Query::all(BOOKS)).await?.rows.iter().map(|r| book_of(&r.id, &r.cells)).collect())
    }

    pub async fn book_values(&self, book: &str) -> Result<Vec<BookValue>> {
        let path = format!("/adminLegacy/forms/books.php?book={}&perpage=all&checkcode={CHECKCODE}", query_encode(book));
        match self.page(path).await {
            Ok(p) => Ok(parse_values(&p)),
            Err(e) if e.kind == Kind::NotFound => Err(not_found(format!("There is no dictionary {book}")).hint("horoshop_admin_dictionaries shows the ids")),
            Err(e) => Err(e),
        }
    }

    /// The editor of one value. It has `names[title][n]` for every language.
    pub async fn book_value_form(&self, book: &str, value: &str) -> Result<Form> {
        let f = [("load", "loadBookValueForm"), ("bookId", book), ("valueId", value), ("checkcode", CHECKCODE)];
        let r = self.post_form("/adminLegacy/js/lookup.php", &f).await?;
        if !r.ok() {
            return Err(not_found(format!("Dictionary {book} has no value {value}")).hint("horoshop_admin_dictionary_values shows the ids"));
        }
        let form = Form::fragment(r.response["html"].as_str().ok_or_else(|| unexpected("The panel gave no editor of the value"))?);
        Ok(form)
    }

    /// Checks the titles (and saves them when not `dry`). `value` is `addnew` for a new one.
    /// `titles` are pairs of a language number and a text.
    pub async fn book_value_save(&self, book: &str, value: &str, titles: &[(u8, String)], dry: bool) -> Result<()> {
        let mut f: Vec<(String, String)> =
            [("action", "save"), ("id", value), ("book", book), ("checkcode", CHECKCODE)].map(|(k, v)| (k.to_string(), v.to_string())).to_vec();
        f.extend(titles.iter().map(|(l, t)| (format!("names[title][{l}]"), t.clone())));
        let mut check = vec![("load".to_string(), "saveBookValue".to_string())];
        check.extend(f.iter().cloned());
        let r = self.post_form("/adminLegacy/js/lookup.php", &check).await?;
        if !r.ok() {
            let why = refusal(&r.response).unwrap_or_else(|| r.message());
            return Err(rejected(format!("The store refused the value: {why}")));
        }
        if dry {
            return Ok(());
        }
        let r = self.send(Req::post_form(SAVER, &f).follow(false)).await?;
        saved(r.status)
    }

    pub async fn book_rename(&self, book: &str, name: &str) -> Result<()> {
        let f = [("action", "edit"), ("book[id]", book), ("book[name]", name)];
        saved(self.send(Req::post_form(SAVER, &f).follow(false)).await?.status)
    }

    pub async fn book_value_delete(&self, book: &str, value: &str) -> Result<()> {
        saved(self.send(Req::get(format!("{SAVER}?id={}&delvalue={}", query_encode(value), query_encode(book))).follow(false)).await?.status)
    }

    pub async fn book_delete(&self, book: &str) -> Result<()> {
        self.grid_delete(BOOKS, &[book.to_string()], None, false).await
    }
}

/// A product template in the list of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub table: String,
}

impl Admin {
    pub async fn templates(&self) -> Result<Vec<Template>> {
        let rows = self.list(&Query::all(TEMPLATES)).await?.rows;
        Ok(rows.iter().map(|r| template_of(&r.id, &r.cells)).collect())
    }
}

/// The cells are the title, the table `h_…` and the icons.
fn template_of(id: &str, cells: &[String]) -> Template {
    let table = cells.iter().find(|c| c.starts_with("h_")).cloned().unwrap_or_default();
    let name = cells.iter().find(|c| !c.is_empty() && **c != table && *c != id).cloned().unwrap_or_default();
    Template { id: id.to_string(), name, table }
}

/// The old savers answer with a redirect and no words.
fn saved(status: u16) -> Result<()> {
    if (200..400).contains(&status) { Ok(()) } else { Err(Error::new(Kind::Rejected, format!("The panel refused the change: HTTP {status}"))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_and_whether_they_can_go() {
        let page = "<table class='datagrid'><tbody><tr id='bookRow_1'><td><div><input type='hidden' value='4' name='names[0][id]'></div><div class=title><div>Бавовна &amp; льон</div></div>
            <a class='control_del' href='#'></a></tr></td><tr id='bookRow_2'><td><input value='9' name='names[1][id]'><div class=title><div>&nbsp;</div></div><a class='control_del_disabled'></a></tr></td></tbody></table>";
        let v = parse_values(page);
        assert_eq!(v[0], BookValue { id: "4".into(), title: "Бавовна & льон".into(), deletable: true });
        assert_eq!((v[1].id.as_str(), v[1].title.as_str(), v[1].deletable), ("9", "", false));
    }

    #[test]
    fn a_system_dictionary_is_known_by_its_table() {
        let own = book_of("370", &["book_370".into(), "Одяг: Розмір".into()]);
        assert_eq!((own.name.as_str(), own.system()), ("Одяг: Розмір", false));
        assert!(book_of("367", &["book_measurement_units".into(), "Одиниці".into()]).system());
    }

    #[test]
    fn a_refusal_has_words() {
        let r = json!({ "selectors": [{ "html": "<div class='s-error'>Значення вже є<a></a></div>" }] });
        assert_eq!(refusal(&r).unwrap(), "Значення вже є");
    }
}
