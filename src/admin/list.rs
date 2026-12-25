//! Walks and searches the lists of the admin panel.
//!
//! The panel keeps the filter, the sorting and the page size of a list in the
//! session. Each answer shows the active filters in its header, so this code
//! reads the state from the answer and does not trust its own memory.

use super::grid::{self, Column, Row};
use super::session::{Admin, CHECKCODE};
use crate::error::{Result, bad_args, unexpected};
use crate::memo::DAY;
use crate::net::Req;
use crate::net::body::query_encode;
use futures_util::future::try_join_all;
use std::collections::HashSet;

/// The page sizes that the panel accepts. Another number falls back to 20.
const STEPS: [usize; 8] = [20, 40, 60, 80, 100, 120, 140, 160];
pub const MAX_WINDOW: usize = 160;

/// One condition on a column of the list. The store does the filtering.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// A label, a column number, or `input:0` for the first text column.
    pub column: String,
    pub test: Test,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    /// A part of the text.
    Text(String),
    /// Option ids or option labels.
    Options(Vec<String>),
    /// From and to, for numbers and for dates `YYYY-MM-DD`. An empty side is open.
    Range(String, String),
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub handler: u32,
    pub parent: Option<String>,
    /// The address of a list that is not `data.php`.
    pub url: Option<String>,
    pub filters: Vec<Filter>,
    pub offset: usize,
    /// None: every row.
    pub limit: Option<usize>,
}

impl Query {
    pub fn all(handler: u32) -> Self {
        Self { handler, ..Self::default() }
    }

    pub fn under(mut self, parent: Option<&str>) -> Self {
        self.parent = parent.map(String::from);
        self
    }

    pub fn first(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn text(mut self, column: &str, value: &str) -> Self {
        self.filters.push(Filter { column: column.into(), test: Test::Text(value.into()) });
        self
    }

    fn address(&self) -> String {
        self.url.clone().unwrap_or_else(|| {
            let parent = self.parent.as_ref().map(|p| format!("&parent={}", query_encode(p))).unwrap_or_default();
            format!("/adminLegacy/data.php?handler={}{parent}", self.handler)
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub rows: Vec<Row>,
    /// How many rows the list has with these filters.
    pub total: usize,
    pub headers: Vec<String>,
    pub columns: Vec<Column>,
    /// Rows that belong to the asked range and did not come. Zero in a good answer.
    pub missing: usize,
}

struct Page {
    rows: Vec<Row>,
    total: usize,
    from: usize,
    window: usize,
    html: String,
}

impl Page {
    fn read(html: String) -> Page {
        let rows = grid::rows(&html);
        let p = grid::pager(&html);
        let total = p.map_or(rows.len(), |p| p.total);
        let window = p.map_or(rows.len(), |p| if p.total == 0 { 0 } else { p.window() }).max(1);
        Page { total, window, from: p.map_or(1, |p| p.from.max(1)), rows, html }
    }

    /// The numbers of the columns whose filter is on.
    fn active(&self) -> Vec<String> {
        grid::columns(&self.html).into_iter().filter(|c| c.active).map(|c| c.param).collect()
    }
}

impl Admin {
    /// Reads a list. One request for the first page, then the other pages in parallel.
    pub async fn list(&self, q: &Query) -> Result<Listing> {
        // The state of a list belongs to its handler, so two readers of one list take turns.
        let _turn = self.list_lock(&format!("list-{}", q.handler)).await;
        let step = window_for(q);
        let mut first = self.first_page(q, step).await?;
        let wanted = q.limit.map_or(first.total, |l| (q.offset + l).min(first.total)).saturating_sub(q.offset.min(first.total));
        let mut out = Listing { total: first.total, headers: grid::headers(&first.html), columns: grid::columns(&first.html), ..Listing::default() };
        let mut rows = self.range(q, &mut first, q.offset, wanted).await?;

        // Lists sort by a column with equal values, so a row can move from one page
        // to another between two requests. A full order over all columns stops that.
        let whole = q.offset == 0 && wanted == first.total;
        if rows.len() < wanted && whole {
            self.fix_order(q, &out.columns).await?;
            let mut again = self.first_page(q, step).await?;
            let known: HashSet<String> = rows.iter().map(|r| r.id.clone()).collect();
            let count = again.total;
            rows.extend(self.range(q, &mut again, 0, count).await?.into_iter().filter(|r| !known.contains(&r.id)));
        }
        out.missing = wanted.saturating_sub(rows.len());
        out.rows = rows;
        Ok(out)
    }

    /// The columns of a list with their filter kinds and options.
    pub async fn list_columns(&self, handler: u32) -> Result<Vec<Column>> {
        let _turn = self.list_lock(&format!("list-{handler}")).await;
        self.known_columns(&Query::all(handler)).await
    }

    /// Brings the list to the asked filters and gives its first page.
    ///
    /// Each request takes 100–400 ms, so this sends only the needed ones: the columns
    /// come from the cache and the state of the session from the last answer.
    async fn first_page(&self, q: &Query, step: usize) -> Result<Page> {
        let known = if q.filters.is_empty() { Vec::new() } else { self.known_columns(q).await? };
        let wanted: Vec<(&Column, &Test)> = q.filters.iter().map(|f| Ok((find_column(&known, &f.column)?, &f.test))).collect::<Result<_>>()?;
        let expected = |active: &[String]| active.len() == wanted.len() && active.iter().all(|a| wanted.iter().any(|(c, _)| c.param == *a));
        let foreign = |active: &[String]| active.iter().any(|a| !wanted.iter().any(|(c, _)| c.param == *a));

        let mut dirty = self.active_filters(q.handler).is_none_or(|a| foreign(&a));
        let mut page = None;
        // The second round runs only when somebody left a filter that the first round did not know.
        for round in 0..2 {
            if dirty && (round > 0 || self.active_filters(q.handler).is_some()) {
                page = Some(self.clear(q).await?);
            }
            for (col, test) in &wanted {
                page = Some(self.filter(q, col, test).await?);
            }
            if page.is_none() {
                page = Some(self.resize(q, step).await?);
            }
            dirty = page.as_ref().is_some_and(|p| !expected(&p.active()));
            if !dirty {
                break;
            }
        }
        let mut page = page.ok_or_else(|| unexpected("The list did not answer"))?;
        if page.rows.len() < page.total.min(q.offset + q.limit.unwrap_or(usize::MAX - q.offset)) && page.window < step {
            page = self.resize(q, step).await?;
        }
        if page.from != 1 {
            page = self.page_of(q, &[("load", "changePage"), ("page", "1")]).await?;
        }
        Ok(page)
    }

    /// One request that gives a page. Remembers which filters are on after it.
    async fn page_of(&self, q: &Query, fields: &[(&str, &str)]) -> Result<Page> {
        let page = Page::read(self.grid(q, fields).await?);
        self.set_active_filters(q.handler, page.active());
        Ok(page)
    }

    async fn resize(&self, q: &Query, step: usize) -> Result<Page> {
        let size = step.to_string();
        self.page_of(q, &[("load", "datagridSetPerPage"), ("value", &size)]).await
    }

    async fn clear(&self, q: &Query) -> Result<Page> {
        let h = q.handler.to_string();
        self.page_of(q, &[("load", "clearFilters"), ("datagridLoad", "true"), ("handler", &h), ("code", CHECKCODE)]).await
    }

    /// The columns with their filters. They change only when a person sets up the list.
    async fn known_columns(&self, q: &Query) -> Result<Vec<Column>> {
        let key = format!("columns-{}", q.handler);
        let ask = async { Ok(grid::columns_json(&grid::columns(&self.resize(q, STEPS[0]).await?.html))) };
        Ok(grid::columns_from(&self.memo.fact(&key, DAY, ask).await?))
    }

    /// The rows `offset..offset + count`, one time each.
    async fn range(&self, q: &Query, first: &mut Page, offset: usize, count: usize) -> Result<Vec<Row>> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let w = first.window;
        let (from, to) = (offset / w + 1, (offset + count - 1) / w + 1);
        let numbers: Vec<usize> = (from..=to).filter(|p| *p != 1).collect();
        let rest = try_join_all(numbers.iter().map(|p| async move {
            let page = p.to_string();
            Ok::<_, crate::error::Error>(grid::rows(&self.grid(q, &[("load", "changePage"), ("page", &page)]).await?))
        }))
        .await?;
        let head = if from == 1 { std::mem::take(&mut first.rows) } else { Vec::new() };
        let mut seen = HashSet::new();
        let skip = offset - (from - 1) * w;
        Ok(head.into_iter().chain(rest.into_iter().flatten()).skip(skip).filter(|r| seen.insert(r.id.clone())).take(count).collect())
    }

    async fn filter(&self, q: &Query, col: &Column, test: &Test) -> Result<Page> {
        let informer = q.handler.to_string();
        let (v1, v2, elems) = match test {
            Test::Text(s) if col.kind == "input" => (s.clone(), String::new(), vec![]),
            Test::Range(a, b) if matches!(col.kind.as_str(), "number" | "date") => (a.clone(), b.clone(), vec![]),
            // One number or one date is a range with equal ends.
            Test::Text(s) if matches!(col.kind.as_str(), "number" | "date") => (s.clone(), s.clone(), vec![]),
            Test::Text(s) if col.kind == "select" => (String::new(), String::new(), option_ids(col, std::slice::from_ref(s))?),
            Test::Options(list) if col.kind == "select" => (String::new(), String::new(), option_ids(col, list)?),
            _ => return Err(bad_args(format!("The column «{}» has a filter of the kind «{}»", col.label, col.kind)).hint(kind_help(&col.kind))),
        };
        let mut f: Vec<(&str, &str)> = vec![
            ("load", "dataGridControl"),
            ("datagridLoad", "true"),
            ("action", "filter"),
            ("type", &col.kind),
            ("param", &col.param),
            ("way", ""),
            ("double", "0"),
            ("informer", &informer),
            ("code", CHECKCODE),
            ("query", ""),
            ("value1", &v1),
            ("value2", &v2),
        ];
        f.extend(elems.iter().map(|e| ("elems[]", e.as_str())));
        self.page_of(q, &f).await
    }

    /// Sorts by every column that can sort. Equal rows are then equal in all columns.
    async fn fix_order(&self, q: &Query, cols: &[Column]) -> Result<()> {
        let informer = q.handler.to_string();
        for (i, c) in cols.iter().enumerate() {
            let double = if i == 0 { "0" } else { "1" };
            self.grid(
                q,
                &[
                    ("load", "dataGridControl"),
                    ("datagridLoad", "true"),
                    ("action", "sorting"),
                    ("type", ""),
                    ("param", &c.param),
                    ("way", "up"),
                    ("double", double),
                    ("informer", &informer),
                    ("code", CHECKCODE),
                    ("query", ""),
                    ("value1", ""),
                    ("value2", ""),
                ],
            )
            .await?;
        }
        Ok(())
    }

    /// One request to the list endpoint. The answer is a part of a page.
    pub async fn grid(&self, q: &Query, fields: &[(&str, &str)]) -> Result<String> {
        let (hid, url) = (q.handler.to_string(), q.address());
        let mut f: Vec<(&str, &str)> = vec![("hid", &hid), ("url", &url)];
        if let Some(p) = &q.parent {
            f.push(("parent", p));
        }
        f.extend_from_slice(fields);
        let r = self.send(Req::post_form("/adminLegacy/js/ajax.datagrid.php", &f)).await?;
        if !r.ok() {
            return Err(
                unexpected(format!("The list {hid} answered HTTP {}", r.status)).hint("This store does not have this section, or the list needs `parent`")
            );
        }
        Ok(r.text().into_owned())
    }

    /// Changes cells of a list as the inline editor does it.
    pub async fn grid_update(&self, handler: u32, rows: &[(String, Vec<(String, String)>)]) -> Result<()> {
        let mut f: Vec<(String, String)> = vec![("load".into(), "dataGridUpdateValues".into()), ("handler".into(), handler.to_string())];
        for (k, (id, cells)) in rows.iter().enumerate() {
            f.push((format!("names[{k}][id]"), id.clone()));
            f.extend(cells.iter().map(|(n, v)| (format!("names[{k}][{n}]"), v.clone())));
        }
        self.post_form("/adminLegacy/js/ajax.datagrid.php", &f).await?.done("The list did not take the new values").map(|_| ())
    }

    /// Deletes rows of a list. `with_modifications` works for products only.
    pub async fn grid_delete(&self, handler: u32, ids: &[String], parent: Option<&str>, with_modifications: bool) -> Result<()> {
        let load = if with_modifications { "removeSelectedGridsAndMods" } else { "removeSelectedGrids" };
        let q = Query::all(handler).under(parent);
        let h = handler.to_string();
        let keys: Vec<String> = (0..ids.len()).map(|i| format!("ids[{i}]")).collect();
        let mut f = vec![("load", load), ("handler", h.as_str())];
        f.extend(keys.iter().zip(ids).map(|(k, v)| (k.as_str(), v.as_str())));
        self.grid(&q, &f).await.map(|_| ())
    }
}

/// The smallest page that holds the asked rows.
fn window_for(q: &Query) -> usize {
    let Some(limit) = q.limit else { return MAX_WINDOW };
    STEPS.into_iter().find(|s| *s >= limit && q.offset.is_multiple_of(*s)).unwrap_or(MAX_WINDOW)
}

/// Finds a column by its number, its label, a part of the label or `input:N`.
pub fn find_column<'a>(cols: &'a [Column], key: &str) -> Result<&'a Column> {
    let k = key.trim().to_lowercase();
    let nth = k.split_once(':').and_then(|(kind, n)| Some((kind.to_string(), n.parse::<usize>().ok()?)));
    let found = match nth {
        Some((kind, n)) => cols.iter().filter(|c| c.kind == kind).nth(n),
        None => cols
            .iter()
            .find(|c| c.param == k)
            .or_else(|| cols.iter().find(|c| c.label.to_lowercase() == k))
            .or_else(|| cols.iter().find(|c| !k.is_empty() && c.label.to_lowercase().contains(&k))),
    };
    found.ok_or_else(|| {
        let list: Vec<String> = cols.iter().map(|c| format!("{} ({}, {})", c.label, c.param, c.kind)).collect();
        bad_args(format!("The list has no column «{key}» with a filter")).hint(format!("Columns: {}", list.join(", ")))
    })
}

fn option_ids(col: &Column, wanted: &[String]) -> Result<Vec<String>> {
    wanted
        .iter()
        .map(|w| {
            let l = w.trim().to_lowercase();
            col.options
                .iter()
                .find(|(id, _)| *id == l)
                .or_else(|| col.options.iter().find(|(_, label)| label.to_lowercase() == l))
                .map(|(id, _)| id.clone())
                .ok_or_else(|| {
                    let list: Vec<String> = col.options.iter().take(40).map(|(i, n)| format!("{n} ({i})")).collect();
                    bad_args(format!("The column «{}» has no option «{w}»", col.label)).hint(format!("Options: {}", list.join(", ")))
                })
        })
        .collect()
}

fn kind_help(kind: &str) -> &'static str {
    match kind {
        "input" => "Give a text",
        "select" => "Give one option or a list of options",
        "number" => "Give {\"from\": 1, \"to\": 100}",
        _ => "Give {\"from\": \"2026-12-01\", \"to\": \"2026-12-31\"}",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parent_cannot_open_another_list() {
        assert_eq!(Query::all(349).under(Some("1&handler=443")).address().matches("handler=").count(), 1);
    }

    fn cols() -> Vec<Column> {
        let c = |param: &str, label: &str, kind: &str, options: &[(&str, &str)]| Column {
            param: param.into(),
            label: label.into(),
            kind: kind.into(),
            active: false,
            options: options.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        };
        vec![c("5314", "Ключ", "input", &[]), c("5315", "Мова", "select", &[("3", "ua"), ("1", "ru")]), c("5316", "Значення", "input", &[])]
    }

    #[test]
    fn the_page_size_fits_the_question() {
        let q = |offset, limit| Query { offset, limit, ..Query::default() };
        assert_eq!(window_for(&q(0, None)), 160);
        assert_eq!(window_for(&q(0, Some(5))), 20);
        assert_eq!(window_for(&q(40, Some(20))), 20);
        assert_eq!(window_for(&q(0, Some(130))), 140);
        assert_eq!(window_for(&q(7, Some(20))), 160);
    }

    #[test]
    fn a_column_has_four_names() {
        let c = cols();
        for k in ["5316", "значення", "знач", "input:1"] {
            assert_eq!(find_column(&c, k).unwrap().param, "5316", "{k}");
        }
        let e = find_column(&c, "ціна").unwrap_err();
        assert!(e.hint.unwrap().contains("Мова (5315, select)"));
        assert_eq!(option_ids(&c[1], &["UA".into(), "1".into()]).unwrap(), ["3", "1"]);
        assert!(option_ids(&c[1], &["de".into()]).is_err());
    }
}
