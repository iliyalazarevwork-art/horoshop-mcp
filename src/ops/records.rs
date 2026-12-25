//! Any record of the admin panel: list, read, change, create, delete.

use super::{Ctx, Op};
use crate::access::Section;
use crate::admin::grid::{self, Column};
use crate::admin::kinds::{self, Delete, Editor, Kind};
use crate::admin::list::{Filter, Listing, Query, Test};
use crate::admin::pages::{self, Page};
use crate::admin::widget::PAGE_ADDRESS;
use crate::admin::{Edit, Form, NEW, Val};
use crate::error::{Kind as ErrorKind, Result, bad_args};
use crate::net::Req;
use crate::op;
use crate::output::short;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use serde_json::{Map, Value, json};

const GROUP: &str = "records";
const ENTITY: &str = "Name or number from horoshop_admin_entities, e.g. coupons, brands, pages, products";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_login_check", "Check the admin login", "Checks that the admin panel accepts the login of this store.", "вхід вход адмінка админка",
        [], login_check).touches(&[]),
    op!(Read "horoshop_admin_entities", "Kinds of records", "Every kind of record in the admin panel, with its name for `entity`.",
        "сутності сущности розділи адмінки разделы список", [], entities).touches(&[]),
    op!(Read "horoshop_admin_list", "List records",
        "A list of the admin panel: search, filters by column, any page. The store does the filtering, so a search in thousands of rows is fast.",
        "список пошук поиск знайти найти товар купон бренд відгук отзыв",
        [
            req("entity", T::Id, ENTITY), opt("search", T::Str, "A part of the text"),
            opt("searchColumn", T::Str, "Column of the search: its title. Default: the first text column"),
            opt("filters", T::Map, "Column title → value. A list for choices, «10..20» for numbers, «2026-12-01..2026-12-31» for dates"),
            opt("parent", T::Id, "Only the records under this page"), opt("offset", T::Int, ""), opt("limit", T::Int, "Default 50"),
            opt("page", T::Int, "Page number from 1, instead of offset"), opt("perPage", T::Int, "Rows on a page"), opt("maxRows", T::Int, "The same as limit"),
            opt("langStatus", T::Bool, "Also say which languages have a text. Up to 30 rows"),
        ], list).reach(section_of, Section::EACH),
    op!(Read "horoshop_admin_record_get", "Read a record",
        "The fields of one record: exact field names for horoshop_admin_record_save. Empty fields are only counted. Ask for a part of a big form with `fields`.",
        "прочитати запис прочитать запись поля форма",
        [
            req("entity", T::Id, ENTITY), req("id", T::Id, "Record id, or addnew for an empty form"), opt("parent", T::Id, "Page id, for a new page or article"),
            opt("fields", T::List(&T::Str), "Only the fields whose name has one of these parts, e.g. seo_title"), opt("options", T::Bool, "Add every choice of the select fields"),
        ], record_get).reach(section_of, Section::EACH),
    op!(Write "horoshop_admin_record_save", "Change or create a record",
        "Sets any fields of any record. Shows «from → to» first. After the save it reads the record again and says what the store did not keep.",
        "змінити запис изменить запись створити создать новий новый зберегти сохранить seo текст бренд купон",
        [
            req("entity", T::Id, ENTITY), req("id", T::Id, "Record id, or addnew to create"),
            opt("set", T::Map, "Exact field name → new value, e.g. {\"names[i18n][3][seo_title]\":\"…\"}. 3 ua, 1 ru, 4 en, 5 pl, 6 ro"),
            opt("append", T::Map, "Field name → text to add at the end"), opt("prepend", T::Map, "Field name → text to add at the start"),
            opt("parent", T::Id, "Page id, for a new page or article"), opt("allowNewFields", T::Bool, "Send names that the form does not have"),
            opt("allowPlaceholderLoss", T::Bool, "Allow a new text without the words {PRICE}, {title}"), opt("verbose", T::Bool, "Full long texts in the answer"), DRY,
        ], record_save).reach(section_of, Section::EACH),
    op!(Delete "horoshop_admin_record_delete", "Delete records", "Deletes records forever. Check the plan: it shows what goes away.",
        "видалити запис удалить запись товар бренд купон сторінку",
        [
            req("entity", T::Id, ENTITY), req("ids", T::List(&T::Id), "Record ids"), opt("parent", T::Id, "Page id, when the records are in a tree. Found by itself for pages and articles"),
            opt("withModifications", T::Bool, "Products: delete their variants too"), DRY,
        ], record_delete).reach(section_of, Section::EACH),
];

async fn login_check(c: &Ctx, _: &Args) -> Result<Value> {
    let v = c.admin().core(Req::get_json("/core-api/admin/security/logged_user")).await?;
    Ok(json!({ "loggedIn": true, "store": c.store().name, "role": v["user"]["role"] }))
}

async fn entities(_: &Ctx, _: &Args) -> Result<Value> {
    let one = |k: &Kind| {
        let mut v = json!({ "entity": k.slug, "title": k.title, "handler": k.handler });
        match k.editor {
            Editor::Form => {}
            Editor::Single(_) => v["note"] = json!("One record for the store: id 1"),
            Editor::Other(how) => v["note"] = json!(format!("Editor: {how}")),
        }
        v
    };
    Ok(json!({ "entities": kinds::ALL.iter().map(one).collect::<Vec<_>>() }))
}

fn kind_of(a: &Args) -> Result<&'static Kind> {
    kinds::find(a.need("entity")?)
}

/// One tool reads orders and brands, so the record says what it touches.
fn section_of(a: &Args) -> Result<&'static [Section]> {
    let kind = kind_of(a)?;
    let ids = a.strs("ids");
    let each = ids.iter().map(String::as_str).chain(a.str("id")).map(|id| kind.sections_of(id));
    Ok(each.max_by_key(|s| s.len()).unwrap_or(kind.sections))
}

/// `10..20` is a range, a list is a choice, anything else is a part of a text.
fn test_of(v: &Value) -> Test {
    match v {
        Value::Array(l) => Test::Options(l.iter().map(text_of).collect()),
        v => {
            let s = text_of(v);
            match s.split_once("..") {
                Some((a, b)) if [a, b].iter().all(|x| x.trim().chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))) => {
                    Test::Range(a.trim().into(), b.trim().into())
                }
                _ => Test::Text(s),
            }
        }
    }
}

async fn list(c: &Ctx, a: &Args) -> Result<Value> {
    let kind = kind_of(a)?;
    if kind.is_single() {
        return Err(bad_args(format!("«{}» is one record", kind.slug)).hint("horoshop_admin_record_get with id 1"));
    }
    if kind.handler == kinds::PAGES {
        return list_pages(c, a).await;
    }
    let mut q = Query::all(c.admin().handler_of(kind).await?).under(a.str("parent"));
    let positive = |k: &str| a.int(k).filter(|n| *n > 0).map(|n| n as usize);
    let limit = positive("limit").or_else(|| positive("maxRows")).or_else(|| positive("perPage")).unwrap_or(50);
    q.offset = match positive("page") {
        Some(p) => (p - 1) * positive("perPage").unwrap_or(limit),
        None => positive("offset").unwrap_or(0),
    };
    q.limit = Some(limit);
    for (column, v) in a.map("filters").into_iter().flatten() {
        q.filters.push(Filter { column: column.clone(), test: test_of(v) });
    }
    let (l, searched) = match (a.str("search").map(str::trim).filter(|s| !s.is_empty()), a.str("searchColumn")) {
        (None, _) => (c.admin().list(&q).await?, None),
        (Some(s), Some(column)) => (c.admin().list(&q.clone().text(column, s)).await?, None),
        (Some(s), None) => search(c, &q, s).await?,
    };
    let mut rows = grid::to_json(&l.rows, &l.headers);
    if a.flag("langStatus") {
        languages_of_rows(c, kind, a.str("parent"), &mut rows).await?;
    }
    let mut out = json!({ "total": l.total, "rows": rows });
    if q.offset + l.rows.len() < l.total {
        out["nextOffset"] = json!(q.offset + l.rows.len());
    }
    if let Some(column) = searched {
        out["searchedIn"] = json!(column);
    }
    if l.missing > 0 {
        out["missing"] = json!(l.missing);
    }
    if l.rows.is_empty() || a.has("filters") {
        out["columns"] = json!(l.columns.iter().map(|x| json!({ "title": x.label, "filter": x.kind })).collect::<Vec<_>>());
    }
    Ok(out)
}

/// Text columns from the most to the least useful for a search without a column.
fn search_order(cols: &[Column], text: &str) -> Vec<String> {
    const BEST: [&str; 9] = ["назв", "заголов", "артикул", "код", "ключ", "знач", "ім", "комент", "e-mail"];
    let code = text.contains(|c: char| c.is_ascii_digit()) && !text.contains(' ');
    // `CLO-76-0011` is an article, «футболка чорна» is a title.
    let place = |l: &str| {
        BEST.iter()
            .position(|b| l.to_lowercase().starts_with(b))
            .map_or(BEST.len(), |i| if code && matches!(BEST[i], "артикул" | "код") { 0 } else { i + 1 })
    };
    let mut text: Vec<&Column> = cols.iter().filter(|c| c.kind == "input").collect();
    text.sort_by_key(|c| place(&c.label));
    text.iter().map(|c| c.param.clone()).collect()
}

/// Looks in one text column after another until something is found.
async fn search(c: &Ctx, q: &Query, text: &str) -> Result<(Listing, Option<String>)> {
    let columns = c.admin().list_columns(q.handler).await?;
    let order = search_order(&columns, text);
    if order.is_empty() {
        return Err(bad_args("This list has no text column to search in").hint("Use filters"));
    }
    let mut last = Listing::default();
    for column in &order {
        last = c.admin().list(&q.clone().text(column, text)).await?;
        if last.total > 0 {
            let label = columns.iter().find(|x| x.param == *column).map(|x| x.label.clone());
            return Ok((last, label));
        }
    }
    Ok((last, None))
}

/// The pages are a tree, not a list, so the search is here and not in the store.
async fn list_pages(c: &Ctx, a: &Args) -> Result<Value> {
    let (words, parent) = (a.str("search").unwrap_or("").trim().to_lowercase(), a.str("parent"));
    let all = c.admin().pages().await?;
    let found: Vec<&Page> = all.iter().filter(|p| p.path.to_lowercase().contains(&words) && parent.is_none_or(|x| p.parent == x)).collect();
    let offset = a.int("offset").unwrap_or(0).max(0) as usize;
    let limit = a.int("limit").unwrap_or(200).max(1) as usize;
    let rows: Vec<Value> = found.iter().skip(offset).take(limit).map(|p| pages::to_json(p)).collect();
    let mut out = json!({ "total": found.len(), "rows": rows });
    if offset + rows.len() < found.len() {
        out["nextOffset"] = json!(offset + rows.len());
    }
    Ok(out)
}

/// The list shows one language. The form of a record shows which languages have a text.
async fn languages_of_rows(c: &Ctx, kind: &Kind, parent: Option<&str>, rows: &mut [Value]) -> Result<()> {
    const MOST: usize = 30;
    if rows.len() > MOST {
        return Err(bad_args(format!("langStatus works for {MOST} rows at most, the list has {}", rows.len())).hint("Use search or limit"));
    }
    let on: Vec<_> = c.admin().languages().await?.into_iter().filter(|l| l.editable).collect();
    let forms = rows.iter().map(|r| async move {
        let t = c.admin().target(kind, r["id"].as_str().unwrap_or(""), parent).await?;
        c.admin().form(&t).await
    });
    let forms = futures_util::future::join_all(forms).await;
    for (row, form) in rows.iter_mut().zip(forms) {
        let form = form?;
        let filled = |id: u8| form.fields.iter().any(|f| f.name.contains(&format!("[{id}][")) && !f.value.trim().is_empty());
        let (yes, no): (Vec<_>, Vec<_>) = on.iter().partition(|l| filled(l.id));
        row["langsFilled"] = json!(yes.iter().map(|l| l.code).collect::<Vec<_>>());
        row["langsEmpty"] = json!(no.iter().map(|l| l.code).collect::<Vec<_>>());
    }
    Ok(())
}

/// The values of payment keys, passwords and tokens never go to the model.
pub fn is_secret(name: &str) -> bool {
    let n = name.to_lowercase();
    // The phrase of the interface translation has the field name «key».
    if n == "names[key]" {
        return false;
    }
    ["password", "secret", "token", "signature", "apikey", "api_key", "private", "[key]", "_key", "key]"].iter().any(|w| n.contains(w))
        && !n.contains("keyword")
}

pub fn masked(value: &str) -> String {
    format!("•••• ({} characters)", value.chars().count())
}

/// `off` are the languages that the store does not use: their empty fields are noise.
fn show_form(form: &Form, only: &[String], options: bool, off: &[u8]) -> Value {
    const SERVICE: [&str; 6] = ["checkcode", "back", "id", "handler", "handlertable", "parent"];
    let parts: Vec<String> = only.iter().map(|s| s.to_lowercase()).collect();
    let asleep = |n: &str| off.iter().any(|l| n.contains(&format!("[i18n][{l}]")));
    let wanted =
        |n: &str| if parts.is_empty() { !SERVICE.contains(&n) && !asleep(n) } else { parts.iter().any(|p| n.to_lowercase().contains(p)) && !asleep(n) };
    let names: Vec<&str> = form.names().into_iter().filter(|n| wanted(n)).collect();
    let (mut fields, mut lists, mut empty, mut unknown) = (Map::new(), Map::new(), Vec::new(), Vec::new());
    for n in &names {
        let Some(v) = form.show(n) else {
            unknown.push(*n);
            continue;
        };
        if let Some(s) = form.select_of(n) {
            // A short list of choices says what else is possible. A long one is a catalog.
            if options || (!parts.is_empty() && s.options.len() <= 40) {
                lists.insert(n.to_string(), json!(s.options.iter().map(|o| json!({ "value": o.value, "label": o.label })).collect::<Vec<_>>()));
            }
        }
        if v.is_empty() {
            empty.push(*n);
        } else if is_secret(n) {
            fields.insert(n.to_string(), json!(masked(&v)));
        } else {
            match form.label(n).filter(|l| !l.is_empty() && *l != v) {
                Some(l) => fields.insert(n.to_string(), json!({ "value": v, "label": l })),
                None => fields.insert(n.to_string(), json!(v)),
            };
        }
    }
    let mut out = json!({ "fields": fields });
    if !empty.is_empty() {
        out["empty"] = json!(empty);
    }
    if !lists.is_empty() {
        out["options"] = json!(lists);
    }
    if !unknown.is_empty() {
        out["notVisible"] = json!({ "fields": unknown, "why": "The panel does not show the stored value of these fields. A save keeps it" });
    }
    let files: Vec<&String> = form.files.iter().filter(|n| wanted(n)).collect();
    if !files.is_empty() {
        out["files"] = json!(files);
    }
    if !parts.is_empty() {
        out["allFields"] = json!(form.names().len());
    }
    out
}

async fn record_get(c: &Ctx, a: &Args) -> Result<Value> {
    let kind = kind_of(a)?;
    let id = a.need("id")?;
    let t = c.admin().target(kind, id, a.str("parent")).await?;
    let (form, langs) = tokio::join!(c.admin().form(&t), c.admin().languages());
    let form = form?;
    let off: Vec<u8> = langs?.iter().filter(|l| !l.editable).map(|l| l.id).collect();
    let mut out = json!({ "entity": kind.slug, "id": id });
    if let (Some(o), Value::Object(f)) = (out.as_object_mut(), show_form(&form, &a.strs("fields"), a.flag("options"), &off)) {
        o.extend(f);
    }
    if id == NEW && out["notVisible"].is_object() {
        out["notVisible"]["why"] = json!("Nothing is chosen here yet, and the store can need it. options:true shows the choices, give one in `set`");
    }
    if kind.handler == kinds::BLOG && id != NEW {
        out["note"] = json!("names[parent] shows the first rubric, not the rubric of this article. horoshop_admin_list shows the real one");
    }
    Ok(out)
}

fn val(v: &Value) -> Val {
    match v {
        Value::Array(l) => Val::Many(l.iter().map(text_of).collect()),
        Value::Null => Val::One(String::new()),
        v => Val::One(text_of(v)),
    }
}

/// The rest of the form says which record the panel saves. With another number and another
/// table there, a change of a brand would become a change of an order.
const SERVICE: &[&str] = &["id", "handler", "handlertable", "extra_handler", "checkcode", "back"];

/// `names[i18n][3][title]` is data, `handler` is not.
fn is_data(field: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    field.split_once('[').is_some_and(|(form, _)| form.bytes().all(word) && !SERVICE.contains(&form))
}

fn edit_of(a: &Args, kind: &Kind) -> Result<Edit> {
    let pairs = |k: &str| a.map(k).into_iter().flatten().map(|(n, v)| (n.clone(), text_of(v))).collect::<Vec<_>>();
    let mut e = Edit {
        set: a.map("set").into_iter().flatten().map(|(n, v)| (n.clone(), val(v))).collect(),
        append: pairs("append"),
        prepend: pairs("prepend"),
        hold: kind.hold.iter().map(|h| h.to_string()).collect(),
        allow_new: a.flag("allowNewFields"),
        allow_placeholder_loss: a.flag("allowPlaceholderLoss"),
        ..Edit::default()
    };
    if e.is_empty() {
        return Err(bad_args("Nothing to change: pass set, append or prepend"));
    }
    if let Some(n) = ["set", "append", "prepend"].iter().filter_map(|k| a.map(k)).flatten().map(|(n, _)| n).find(|n| !is_data(n)) {
        return Err(bad_args(format!("«{n}» is not a field of data")).hint("Fields look like names[…] or extra[…]. horoshop_admin_record_get shows them"));
    }
    // A mask from horoshop_admin_record_get must never become the real key.
    if let Some((n, _)) = e.set.iter().find(|(_, v)| matches!(v, Val::One(s) if s.contains("••••"))) {
        return Err(bad_args(format!("«{n}» has a mask instead of a value")).hint("Leave the field out, then the store keeps its value"));
    }
    // The form shows these fields with a wrong value, also after a good save.
    e.blind = e.set.iter().map(|(n, _)| n.clone()).filter(|n| kind.hold.contains(&n.as_str())).collect();
    Ok(e)
}

const SLUG: &str = "names[name][slug]";

/// The store keeps a new address of a page only together with the address node of the parent.
async fn with_address(c: &Ctx, e: &mut Edit, id: &str, parent: Option<&str>) -> Result<()> {
    let Some(at) = e.set.iter().position(|(n, _)| n == SLUG) else { return Ok(()) };
    if e.set.iter().any(|(n, _)| n == "names[name][parent]") {
        return Ok(());
    }
    let parent = match (parent, e.set.iter().find(|(n, _)| n == "names[parent]")) {
        (Some(p), _) => p.to_string(),
        (None, Some((_, Val::One(p)))) => p.clone(),
        _ if id != NEW => c.admin().page_by(id).await?.parent,
        _ => return Err(bad_args("A new page with an address needs `parent`")),
    };
    let Val::One(wanted) = e.set[at].1.clone() else { return Err(bad_args("The address is one text")) };
    let s = c.admin().slug(&wanted, PAGE_ADDRESS, if id == NEW { "0" } else { id }, &parent).await?;
    e.set[at].1 = Val::One(s.slug);
    e.named("address parent", "names[name][parent]", s.parent);
    e.blind.push("names[name][parent]".into());
    Ok(())
}

async fn record_save(c: &Ctx, a: &Args) -> Result<Value> {
    let kind = kind_of(a)?;
    let (id, parent) = (a.need("id")?, a.str("parent"));
    if kind.slug == "coupons" && matches!(id, NEW | "0") {
        return Err(bad_args("The panel has no form for one new coupon").hint("horoshop_admin_coupons_generate makes them, count:1 is one coupon"));
    }
    let mut e = edit_of(a, kind)?;
    if kind.handler == kinds::PAGES && !kind.is_single() {
        // The form of a new page does not say which parent it has.
        if let (NEW, Some(p), false) = (id, parent, e.set.iter().any(|(n, _)| n == "names[parent]")) {
            e.set("names[parent]", p);
        }
        if id == NEW && !e.set.iter().any(|(n, _)| n == "names[handler]") {
            return Err(bad_args("A new page needs a template: names[handler]").hint("horoshop_admin_category_create and horoshop_admin_page_create choose it. record_get with id addnew and fields [\"handler\"] shows the templates"));
        }
        with_address(c, &mut e, id, parent).await?;
    }
    let mut out = if matches!(id, NEW | "0") && !kind.is_single() {
        c.admin().create(kind, parent, &e, a.dry()).await?
    } else {
        let t = c.admin().target(kind, id, parent).await?;
        c.admin().edit(&t, &e, a.dry()).await?
    };
    out["entity"] = json!(kind.slug);
    if out.get("id").is_none() {
        out["id"] = json!(id);
    }
    Ok(out)
}

/// The records from the list of ids that exist, with a title for the plan.
async fn present(c: &Ctx, kind: &Kind, ids: &[String], parent: Option<&str>) -> Result<Vec<(String, String)>> {
    if kind.handler == kinds::PAGES {
        return Ok(c.admin().pages().await?.into_iter().filter(|p| ids.contains(&p.id)).map(|p| (p.id, p.path)).collect());
    }
    // The editor of one record is quick. A list can have thousands of rows.
    let checks = ids.iter().map(|id| async move {
        let t = c.admin().target(kind, id, parent).await?;
        match c.admin().form(&t).await {
            Ok(f) => Ok(Some((id.clone(), title_of(&f)))),
            Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::UnexpectedPage) => Ok(None),
            Err(e) => Err(e),
        }
    });
    futures_util::future::join_all(checks).await.into_iter().filter_map(Result::transpose).collect()
}

/// A name of a record for people: its title, its code or its first text.
fn title_of(f: &Form) -> String {
    let names = f.names();
    let filled = |n: &&str| f.get(n).is_some_and(|v| !v.trim().is_empty() && v.parse::<f64>().is_err());
    let best = ["title]", "name]", "article]", "code]", "[key]"]
        .iter()
        .find_map(|end| names.iter().copied().filter(|n| n.starts_with("names[") && n.ends_with(end)).find(|n| filled(n)));
    best.or_else(|| names.iter().copied().filter(|n| n.starts_with("names[")).find(|n| filled(n)))
        .and_then(|n| f.get(n))
        .map(|v| short(v, 80))
        .unwrap_or_default()
}

async fn record_delete(c: &Ctx, a: &Args) -> Result<Value> {
    let kind = kind_of(a)?;
    if let Delete::No(why) = kind.delete {
        return Err(bad_args(format!("«{}» has nothing to delete here", kind.slug)).hint(why));
    }
    let (ids, parent) = (a.strs("ids"), a.str("parent"));
    if ids.is_empty() {
        return Err(bad_args("ids is empty"));
    }
    let with_variants = a.flag("withModifications") && kind.handler == kinds::PRODUCTS;
    let there = present(c, kind, &ids, parent).await?;
    let gone: Vec<&String> = ids.iter().filter(|id| !there.iter().any(|(t, _)| t == *id)).collect();
    let names: Vec<Value> = there.iter().map(|(id, t)| json!({ "id": id, "title": t })).collect();
    let mut out = json!({ "entity": kind.slug, "dryRun": a.dry() });
    if !gone.is_empty() {
        out["notFound"] = json!(gone);
    }
    if a.dry() {
        out["willDelete"] = json!(names);
        out["warning"] = json!(if kind.handler == kinds::PRODUCTS && !with_variants {
            "No way back. Variants of these products stay: withModifications:true deletes them too"
        } else {
            "No way back"
        });
        return Ok(out);
    }
    if there.is_empty() {
        out["deleted"] = json!([]);
        out["alreadyGone"] = json!(true);
        return Ok(out);
    }
    let list: Vec<String> = there.iter().map(|(id, _)| id.clone()).collect();
    match kind.delete {
        Delete::Tree => {
            for id in &list {
                c.admin().send(Req::get(format!("/adminLegacy/savers/pages.php?del={id}&back=index.php")).follow(false)).await?;
            }
        }
        Delete::Status => {
            for id in &list {
                delete_status(c, id).await?;
            }
        }
        _ => c.admin().grid_delete(c.admin().handler_of(kind).await?, &list, parent, with_variants).await?,
    }
    let left = present(c, kind, &list, parent).await?;
    out["deleted"] =
        json!(there.iter().filter(|(id, _)| !left.iter().any(|(l, _)| l == id)).map(|(id, t)| json!({ "id": id, "title": t })).collect::<Vec<_>>());
    if !left.is_empty() {
        out["notDeleted"] = json!(left.iter().map(|(id, _)| id).collect::<Vec<_>>());
    }
    Ok(out)
}

/// An order status goes away only when no order has it.
async fn delete_status(c: &Ctx, id: &str) -> Result<()> {
    let ask = c.admin().post_form("/adminLegacy/js/lookup.php", &[("load", "status_remove_ask"), ("id", id)]).await?;
    let easy = &ask.response["isEasy"];
    if easy == &json!(false) || easy == &json!(0) {
        return Err(bad_args(format!("Orders use the status {id}")).hint("Move these orders to another status first"));
    }
    c.admin().post_form("/adminLegacy/js/lookup.php", &[("load", "status_remove"), ("id", id)]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_value_says_its_kind() {
        assert_eq!(test_of(&json!("10..20")), Test::Range("10".into(), "20".into()));
        assert_eq!(test_of(&json!("2026-12-01..")), Test::Range("2026-12-01".into(), "".into()));
        assert_eq!(test_of(&json!("a..b")), Test::Text("a..b".into()));
        assert_eq!(test_of(&json!(["Так"])), Test::Options(vec!["Так".into()]));
    }

    #[test]
    fn an_article_and_a_title_are_searched_in_different_columns() {
        let col = |p: &str, l: &str, k: &str| Column { param: p.into(), label: l.into(), kind: k.into(), active: false, options: vec![] };
        let cols = [col("1", "Посилання", "input"), col("2", "Артикул", "input"), col("3", "Назва", "input"), col("4", "Ціна", "number")];
        assert_eq!(search_order(&cols, "футболка чорна"), ["3", "2", "1"]);
        assert_eq!(search_order(&cols, "CLO-76-0011"), ["2", "3", "1"]);
    }

    #[test]
    fn a_change_cannot_move_to_another_record() {
        let brands = kinds::find("brands").unwrap();
        let save = |k: &str, field: &str| edit_of(&Args(json!({ k: { field: "443" }, "allowNewFields": true }).as_object().unwrap().clone()), brands);
        for field in ["id", "handler", "handlertable", "extra_handler", "handler[x]", " handler[x]", "id[", "x\0[a]"] {
            assert!(save("set", field).is_err() && save("append", field).is_err(), "«{field}»");
        }
        for field in ["names[i18n][3][title]", "extra[wfp]", "payment_type[icon]", "names[handler]"] {
            assert!(save("set", field).is_ok(), "«{field}»");
        }
    }

    #[test]
    fn keys_are_masked_and_a_mask_never_goes_back() {
        assert!(is_secret("names[monobank][token]") && is_secret("extra[wfp_secret_key]") && !is_secret("names[i18n][3][seo_keywords]"));
        let f = Form::fragment("<input name='names[api_token]' value='abcdef'><input name='names[title]' value='Бренд'><input name='names[x]' value=''>");
        let v = show_form(&f, &[], false, &[]);
        assert_eq!(v["fields"]["names[api_token]"], "•••• (6 characters)");
        assert_eq!((&v["fields"]["names[title]"], &v["empty"]), (&json!("Бренд"), &json!(["names[x]"])));
        let a = Args(json!({"entity":"payment_settings","set":{"names[api_token]":"•••• (6 characters)"}}).as_object().unwrap().clone());
        assert!(edit_of(&a, kinds::find("payment_settings").unwrap()).unwrap_err().message.contains("mask"));
        assert_eq!(title_of(&f), "Бренд");
    }
}
