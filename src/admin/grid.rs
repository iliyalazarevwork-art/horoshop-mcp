//! A list of the admin panel («data grid»): its rows, its pager, its columns.

use super::form::Form;
use crate::html::{self, Tag};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub id: String,
    /// The text of the cell that holds the id. For products it is the article.
    pub code: Option<String>,
    /// The visible text of every cell. An empty cell stays, so the positions are stable.
    pub cells: Vec<String>,
    /// The inputs of the row, by the field name inside `names[n][…]`.
    pub inputs: Vec<(String, String)>,
    /// The markup of the cell that points at a record (`data-record`), without its script.
    pub source: Option<String>,
}

impl Row {
    pub fn input(&self, name: &str) -> Option<&str> {
        self.inputs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pager {
    pub from: usize,
    pub to: usize,
    pub total: usize,
}

impl Pager {
    pub fn window(&self) -> usize {
        (self.to + 1).saturating_sub(self.from).max(1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The number that the filter of the grid expects. It differs between stores.
    pub param: String,
    pub label: String,
    /// `input`, `select`, `number` or `date`.
    pub kind: String,
    /// True when a filter on this column is on in the session.
    pub active: bool,
    /// The choices of a `select` filter: id and label.
    pub options: Vec<(String, String)>,
}

/// Reads the rows. Each one is `<tr id="dataGridRow_k">` with a hidden `names[k][id]`.
pub fn rows(src: &str) -> Vec<Row> {
    let tags: Vec<Tag> = html::tags(src).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tags.len() {
        let t = &tags[i];
        i += 1;
        if !(t.opens("tr") && t.raw_attr("id").is_some_and(|id| id.starts_with("dataGridRow_"))) {
            continue;
        }
        // The cells of this row. Tables inside a cell do not count.
        let (mut depth, mut open) = (0usize, None::<usize>);
        let mut cells: Vec<&str> = Vec::new();
        while i < tags.len() {
            let c = &tags[i];
            let new_row = c.opens("tr") && depth == 0;
            if new_row || (c.closes("tr") && depth == 0) || (c.closes("table") && depth == 0) {
                if let Some(at) = open.take() {
                    cells.push(&src[at..c.start]);
                }
                if !new_row {
                    i += 1;
                }
                break;
            }
            if c.opens("table") {
                depth += 1;
            } else if c.closes("table") {
                depth -= 1;
            } else if depth == 0 && c.is("td") {
                if let Some(at) = open.take() {
                    cells.push(&src[at..c.start]);
                }
                if !c.close {
                    open = Some(c.end);
                }
            }
            i += 1;
        }
        if let Some(row) = row(&cells) {
            out.push(row);
        }
    }
    out
}

fn row(cells: &[&str]) -> Option<Row> {
    let mut r = Row { cells: cells.iter().map(|c| html::text(c)).collect(), ..Row::default() };
    r.source = cells.iter().find(|c| c.contains("data-record=")).map(|c| c.split("<script").next().unwrap_or(c).to_string());
    for (n, cell) in cells.iter().enumerate() {
        let f = Form::fragment(cell);
        for name in f.names() {
            let Some(field) = field_of(name) else { continue };
            let value = f.show(name).unwrap_or_default();
            if field == "id" {
                if r.id.is_empty() {
                    r.id = value;
                    r.code = Some(r.cells[n].clone()).filter(|c| !c.is_empty());
                }
            } else {
                r.inputs.push((field.to_string(), value));
            }
        }
    }
    (!r.id.is_empty()).then_some(r)
}

/// `names[14][price]` → `price`.
fn field_of(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("names[")?;
    let (n, rest) = rest.split_once("][")?;
    n.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    rest.strip_suffix(']').filter(|f| !f.contains('['))
}

/// Reads «1–20 з 384». The word between the numbers depends on the language, so
/// only the numbers matter: the last one is the total.
pub fn pager(src: &str) -> Option<Pager> {
    let t = html::tags(src).find(|t| !t.close && t.has_class("pages"))?;
    let text = html::text(html::inner(src, &t));
    let nums: Vec<usize> = text.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    let total = *nums.last()?;
    let from = if nums.len() >= 2 { nums[0] } else { 1 };
    let to = if nums.len() >= 3 { nums[1] } else { total };
    Some(Pager { from, to, total })
}

/// Reads the columns that have a filter. The call in the header is
/// `dataGridControl('filter', '<grid>','<kind>','<param>', …)`.
pub fn columns(src: &str) -> Vec<Column> {
    let mut out: Vec<Column> = Vec::new();
    for seg in split_headers(src) {
        // The sorting links come first, so look for the control of the filter.
        let control = seg.match_indices("dataGridControl(").map(|(at, _)| quoted(&seg[at..]).take(4).collect::<Vec<_>>()).find(|a| a.first() == Some(&"filter"));
        let Some([_, _, kind, param]) = control.as_deref() else { continue };
        if param.is_empty() || out.iter().any(|c| c.param == *param) {
            continue;
        }
        let head = html::tags(seg).next();
        // `act filter` is a filter, `act sort` is only the sorting.
        let active = head.is_some_and(|t| t.has_class("filter"));
        out.push(Column { param: param.to_string(), label: header_label(seg), kind: kind.to_string(), active, options: choices(seg) });
    }
    out
}

/// The labels of all columns in the order of the cells, the ones without a filter too.
pub fn headers(src: &str) -> Vec<String> {
    split_headers(src).map(header_label).collect()
}

/// The header row is so broken that open and close tags do not match. The text
/// between two `<th` is always one column.
fn split_headers(src: &str) -> impl Iterator<Item = &str> {
    let starts: Vec<usize> = html::tags(src).filter(|t| t.opens("th")).map(|t| t.start).collect();
    let end = html::tags(src)
        .find(|t| t.opens("tr") && t.raw_attr("id").is_some_and(|id| id.starts_with("dataGridRow_")))
        .map_or(src.len(), |t| t.start);
    (0..starts.len()).map(move |i| {
        let stop = starts.get(i + 1).copied().unwrap_or(end).max(starts[i]);
        &src[starts[i]..stop]
    })
}

fn header_label(seg: &str) -> String {
    let link = html::tags(seg).find(|t| t.opens("a") && t.raw_attr("class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c.starts_with("sort"))));
    match link {
        Some(t) => html::text(html::inner(seg, &t)),
        None => {
            let cell = html::tags(seg).next().map_or(seg, |t| html::inner(seg, &t));
            html::text(cell).chars().take(60).collect()
        }
    }
}

/// The options of a filter with checkboxes: `<label><input value='3'>ua</label>`.
fn choices(seg: &str) -> Vec<(String, String)> {
    html::tags(seg)
        .filter(|t| t.opens("input") && t.raw_attr("type") == Some("checkbox"))
        .filter_map(|t| {
            let value = t.attr("value").filter(|v| v != "-1")?;
            let rest = &seg[t.end..];
            Some((value.into_owned(), html::text(&rest[..rest.find("</label>").unwrap_or(0)])))
        })
        .collect()
}

fn quoted(s: &str) -> impl Iterator<Item = &str> {
    s.split('\'').skip(1).step_by(2)
}

/// Columns for the cache on the disk.
pub fn columns_json(cols: &[Column]) -> Value {
    json!(cols.iter().map(|c| json!([c.param, c.label, c.kind, c.options])).collect::<Vec<_>>())
}

pub fn columns_from(v: &Value) -> Vec<Column> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let options = |v: &Value| v.as_array().into_iter().flatten().map(|o| (text(&o[0]), text(&o[1]))).collect();
    v.as_array().into_iter().flatten().map(|c| Column { param: text(&c[0]), label: text(&c[1]), kind: text(&c[2]), active: false, options: options(&c[3]) }).collect()
}

/// Rows as JSON for an answer: the id and the cells under the names of the columns.
pub fn to_json(rows: &[Row], headers: &[String]) -> Vec<Value> {
    rows.iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("id".into(), json!(r.id));
            let named = headers.len() == r.cells.len();
            for (i, cell) in r.cells.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
                let key = if named && !headers[i].is_empty() { headers[i].clone() } else { format!("c{i}") };
                m.entry(key).or_insert_with(|| json!(cell));
            }
            Value::Object(m)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: &str = r##"<table><thead><tr>
      <th class=a class=b><a class="sort" href="#">Код</a><i onclick="dataGridControl('filter', '17','input','4501', this)"></i></th>
      <th class='nodrop act sort' class=''><a class='sortup' onclick="dataGridControl('sorting','17','','4508','up')">Ціна</a><i onclick="dataGridControl('filter','17','number','4508')"></th>
      <th class='nodrop act filter ' class='act filter '><a class='sort'>Мова</a><label><input type='checkbox' value='-1' onchange="dataGridControl('filter', '17','select','4510')">All</label>
        <label><input checked type='checkbox' value='3'>ua</label></th><th>Дії</th></tr></td></thead>
      <tr id="dataGridRow_0" class=x><td><input type=hidden name="names[0][id]" value="536">ART-1</td>
        <td><span>299.00</span><input name="names[0][price]" value="299.00"><script>$('a').mask({x:1})</script></td>
        <td><input type=hidden name="names[0][show]" value=0><input type=checkbox name="names[0][show]" value=1 checked></td><td></td></tr>
      <tr id='dataGridRow_1'><td><input type=hidden name="names[1][id]" value="537">ART&amp;2<table><tr><td>in</td></tr></table></td><td></td><td>
        <input type=hidden name="names[1][show]" value=0><input type=checkbox name="names[1][show]" value=1></td></tr></table>
      <div class="datagrid-pager"><div class="pages"><span>1–2</span> з 384</div></div>"##;

    #[test]
    fn rows_have_an_id_a_code_and_their_inputs() {
        let r = rows(GRID);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].id.as_str(), r[0].code.as_deref()), ("536", Some("ART-1")));
        assert_eq!(r[0].cells, ["ART-1", "299.00", "", ""]);
        assert_eq!((r[0].input("price"), r[0].input("show")), (Some("299.00"), Some("1")));
        assert_eq!((r[1].code.as_deref(), r[1].input("show")), (Some("ART&2 in"), Some("0")));
    }

    #[test]
    fn pager_reads_numbers_in_any_language() {
        assert_eq!(pager(GRID), Some(Pager { from: 1, to: 2, total: 384 }));
        assert_eq!(pager("<div class=pages>7</div>"), Some(Pager { from: 1, to: 7, total: 7 }));
        assert_eq!(pager("<div></div>"), None);
    }

    #[test]
    fn columns_come_from_the_broken_header() {
        let c = columns(GRID);
        assert_eq!(c.len(), 3);
        assert_eq!((c[0].param.as_str(), c[0].label.as_str(), c[0].kind.as_str()), ("4501", "Код", "input"));
        assert_eq!((c[1].label.as_str(), c[1].active), ("Ціна", false));
        assert_eq!((c[2].active, c[2].options.as_slice()), (true, &[("3".to_string(), "ua".to_string())][..]));
        assert_eq!(headers(GRID), ["Код", "Ціна", "Мова", "Дії"]);
        let j = to_json(&rows(GRID), &headers(GRID));
        assert_eq!(j[0]["Ціна"], "299.00");
    }
}
