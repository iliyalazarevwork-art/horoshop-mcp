//! The two importers of the panel: a supplier's price list, and photos by article.

use super::images::sniff;
use super::products::{export, find_products};
use super::{Ctx, Op};
use crate::access::Level;
use crate::error::{Result, bad_args, needs_confirm, rejected, unexpected};
use crate::net::body::query_encode;
use crate::net::{self, File, Http, Multipart, Req};
use crate::op;
use crate::schema::{Args, DRY, T, opt, req, text_of};
use futures_util::future::try_join_all;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const GROUP: &str = "products";
const ROOT: &str = "/priceListImport";
const ARTICLE: &str = "article";
const SKIP: &str = "-1";
const STEPS: i64 = 60;
/// A file with more rows needs a clear yes.
const FEW_ROWS: usize = 50;
const STEP_WAIT: Duration = Duration::from_millis(1500);
/// Rows of the log that are read one by one. The full log is the Excel link.
const LOG_ROWS: usize = 100;

const MAX_FILES: usize = 500;
const MAX_FILE: u64 = 5 * 1024 * 1024;
const MAX_TOTAL: u64 = 256 * 1024 * 1024;
const CHECK_AT_ONCE: usize = 200;
const UPLOADS_AT_ONCE: usize = 4;
const ASSIGN_AT_ONCE: usize = 100;
const JWT: &str = "/core-api/admin/jwt/project-jwt/import-metadata";

const URL: &str = "Address of the price file (xlsx, xls, csv, xml). The store downloads it, so it must be public";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_price_import_parse", "Read a supplier price file",
        "Reads a price file by address: its columns, sample rows, where each column would go, the settings and the suppliers. Changes nothing.",
        "прайс постачальник поставщик імпорт импорт excel csv колонки",
        [req("url", T::Str, URL), opt("targetSearch", T::Str, "Show the fields of a product with these letters"), opt("sampleRows", T::Int, "Default 5")],
        parse),
    op!(Destructive "horoshop_admin_price_import_run", "Import a supplier price file",
        "Imports a price file into the catalog. Look first with price_import_parse. By default new products are created and existing ones updated.",
        "прайс постачальник поставщик імпорт импорт оновити ціни залишки",
        [
            req("url", T::Str, URL),
            opt("columns", T::List(&T::Any), "One target for each column of the file: a field name or value from parse, null to skip. Default: by the headers"),
            opt("settings", T::Map, "new, exist, missed, images: values from parse. «doNothing» means: create, update, leave. imageAppend keeps the old photos"),
            opt("supplierId", T::Id, "Default: the first one"), opt("includeFirstRow", T::Bool, "The first row is data, not headers"),
            opt("confirm", T::Bool, "Needed for a file with more than 50 rows"),
            opt("confirmCatalogWide", T::Bool, "Needed when `missed` changes products that are not in the file"),
            opt("maxSteps", T::Int, "Default 60"), DRY,
        ], run)
    // `run` asks for the right to delete by itself: the columns say if the file has photos.
    .need(|_| Level::WRITE_ONLY, Level::FULL),
    op!(Destructive "horoshop_admin_import_images", "Upload photos by article",
        "Adds photos to products by file names: ART.jpg, ART@2.jpg, ART@gallery_common@1.jpg. With keepExistingGallery:false the old photos are removed.",
        "фото зображення картинки изображения завантажити галерея",
        [
            opt("files", T::List(&T::Str), "Absolute paths"), opt("dir", T::Str, "Or a folder, not its subfolders"),
            opt("keepExistingGallery", T::Bool, "Default true. false needs the access full"), DRY,
        ], import_images)
    .need(|a| if a.bool("keepExistingGallery") == Some(false) { Level::FULL } else { Level::WRITE_ONLY }, Level::FULL),
];

// ---- price file ---------------------------------------------------------

/// One field of a product that a column can go to.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    group: String,
    label: String,
    value: String,
    names: Vec<String>,
}

fn targets(response: &Value) -> Vec<Target> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for g in list(&response["availableGroups"]) {
        for o in list(&g["options"]) {
            let label = text_of(&o["label"]);
            let mut names: Vec<String> = list(&o["translations"]).iter().map(text_of).collect();
            names.push(label.clone());
            out.push(Target { group: text_of(&g["name"]), label, value: text_of(&o["value"]), names });
        }
    }
    out
}

/// A target by its value or by its whole name in any language. Never by a part of it.
fn target_of<'a>(all: &'a [Target], wanted: &str) -> Option<&'a Target> {
    let w = wanted.trim().to_lowercase();
    if w.is_empty() {
        return None;
    }
    all.iter()
        .find(|t| t.value == wanted)
        .or_else(|| all.iter().find(|t| t.label.to_lowercase() == w))
        .or_else(|| all.iter().find(|t| t.names.iter().any(|n| n.to_lowercase() == w)))
}

struct Parsed {
    token: String,
    rows: Vec<Vec<String>>,
    total: i64,
    targets: Vec<Target>,
}

/// `rows` comes as JSON text or as an array.
fn rows_of(v: &Value) -> Vec<Vec<String>> {
    let decoded;
    let v = match v.as_str() {
        Some(s) => {
            decoded = serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
            &decoded
        }
        None => v,
    };
    let cells = |r: &Value| match r {
        Value::Array(a) => a.iter().map(text_of).collect(),
        Value::Object(o) => o.values().map(text_of).collect(),
        _ => Vec::new(),
    };
    match v {
        Value::Array(a) => a.iter().map(cells).collect(),
        Value::Object(o) => o.values().map(cells).collect(),
        _ => Vec::new(),
    }
}

async fn parse_file(c: &Ctx, url: &str) -> Result<Parsed> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(bad_args("url starts with http:// or https://"));
    }
    c.admin().warm_up().await?;
    let r = c.admin().post_json(format!("{ROOT}/parser/parseRemoteFile"), &json!({ "url": url })).await?;
    let r = r.done("The store could not read the file (a wrong address, or not a price list)")?.response;
    let token = r["token"].as_str().ok_or_else(|| unexpected("The import gave no token"))?.to_string();
    let rows = rows_of(&r["rows"]);
    let total = r["allRowsCount"].as_i64().unwrap_or(rows.len() as i64);
    Ok(Parsed { token, rows, total, targets: targets(&r) })
}

/// What each column goes to: the order of the caller, or by the headers.
fn mapping(p: &[Target], header: &[String], wanted: Option<&[Value]>) -> Result<Vec<Option<Target>>> {
    let out: Vec<Option<Target>> = match wanted {
        None => header.iter().map(|h| target_of(p, h).cloned()).collect(),
        Some(w) if w.len() != header.len() => {
            return Err(bad_args(format!("columns has {} entries, the file has {} columns", w.len(), header.len()))
                .hint(format!("Columns of the file: {}", header.join(" | "))));
        }
        Some(w) => w
            .iter()
            .map(|v| match text_of(v).as_str() {
                "" | SKIP => Ok(None),
                name => target_of(p, name)
                    .cloned()
                    .map(Some)
                    .ok_or_else(|| bad_args(format!("There is no field «{name}»")).hint("Find it with price_import_parse targetSearch")),
            })
            .collect::<Result<_>>()?,
    };
    let mut seen = Vec::new();
    for t in out.iter().flatten() {
        if seen.contains(&&t.value) {
            return Err(bad_args(format!("Two columns go to «{}»", t.label)).hint("Pass columns with null for one of them"));
        }
        seen.push(&t.value);
    }
    Ok(out)
}

async fn choices(c: &Ctx, token: &str) -> Result<(Vec<Value>, Vec<Value>)> {
    let list = |v: Value| v.as_array().cloned().unwrap_or_default();
    let settings = c.admin().get_json(format!("{ROOT}/settings/getAvailableSettings/?token={}", query_encode(token))).await?.done("No import settings")?;
    let suppliers = c.admin().post_json(format!("{ROOT}/settings/getSuppliersData"), &json!({})).await?.done("No suppliers")?;
    Ok((list(settings.response["settings"].clone()), list(suppliers.response["suppliers"].clone())))
}

/// The settings of the import: the defaults of the store, then the values of the caller.
fn import_settings(available: &[Value], wanted: Option<&Map<String, Value>>) -> Result<Map<String, Value>> {
    let mut out: Map<String, Value> = available.iter().map(|s| (text_of(&s["systemName"]), s["defaultValue"].clone())).collect();
    for (name, v) in wanted.into_iter().flatten() {
        let setting = available.iter().find(|s| s["systemName"] == json!(name));
        let values: Vec<String> = setting.and_then(|s| s["options"].as_array()).into_iter().flatten().map(|o| text_of(&o["value"])).collect();
        if !values.contains(&text_of(v)) {
            let names: Vec<&String> = out.keys().collect();
            return Err(bad_args(format!("settings.{name} cannot be «{}»", text_of(v))).hint(format!("Settings {names:?}; values of this one: {values:?}")));
        }
        out.insert(name.clone(), v.clone());
    }
    Ok(out)
}

fn short_settings(available: &[Value]) -> Value {
    json!(
        available
            .iter()
            .map(|s| {
                let options: Vec<Value> = s["options"].as_array().into_iter().flatten().map(|o| json!([o["value"], o["title"]])).collect();
                json!({ "name": s["systemName"], "title": s["title"], "default": s["defaultValue"], "values": options })
            })
            .collect::<Vec<_>>()
    )
}

async fn parse(c: &Ctx, a: &Args) -> Result<Value> {
    let p = parse_file(c, a.need("url")?).await?;
    let (settings, suppliers) = choices(c, &p.token).await?;
    let header = p.rows.first().cloned().unwrap_or_default();
    let n = a.int("sampleRows").unwrap_or(5).clamp(0, 50) as usize;
    let columns: Vec<Value> =
        header.iter().enumerate().map(|(i, h)| json!({ "column": i, "header": h, "wouldGoTo": target_of(&p.targets, h).map(|t| &t.label) })).collect();
    let mut out = json!({
        "rowsWithHeader": p.total,
        "columns": columns,
        "sample": p.rows.iter().skip(1).take(n).collect::<Vec<_>>(),
        "settings": short_settings(&settings),
        "suppliers": suppliers,
        "targetCount": p.targets.len(),
    });
    if let Some(q) = a.str("targetSearch") {
        let q = q.to_lowercase();
        let found: Vec<Value> = p
            .targets
            .iter()
            .filter(|t| t.names.iter().any(|n| n.to_lowercase().contains(&q)))
            .take(60)
            .map(|t| json!({ "label": t.label, "value": t.value, "group": t.group }))
            .collect();
        out["targets"] = json!(found);
    }
    Ok(out)
}

/// The messages of one row. Code 0 means «done».
fn row_problems(info: &Value) -> Vec<Value> {
    info.as_array()
        .into_iter()
        .flatten()
        .filter(|m| !m["code"].is_null() && text_of(&m["code"]) != "0")
        .map(|m| json!({ "code": m["code"], "message": m["message"] }))
        .collect()
}

/// True when a column goes to a gallery and the settings do not keep what is there.
fn replaces_photos(map: &[Option<Target>], config: &Map<String, Value>) -> bool {
    let is_gallery = |t: &Target| serde_json::from_str::<Value>(&t.value).is_ok_and(|v| v["type"] == "gallery");
    map.iter().flatten().any(is_gallery) && config.get("images").map(text_of).as_deref() != Some("imageAppend")
}

async fn run(c: &Ctx, a: &Args) -> Result<Value> {
    let p = parse_file(c, a.need("url")?).await?;
    let (settings, suppliers) = choices(c, &p.token).await?;
    let header = p.rows.first().cloned().ok_or_else(|| bad_args("The file has no rows"))?;
    let map = mapping(&p.targets, &header, a.has("columns").then(|| a.list("columns")))?;
    let Some(article_at) = map.iter().position(|t| t.as_ref().is_some_and(|t| t.value == ARTICLE)) else {
        return Err(
            bad_args("No column goes to the article").hint(format!("Columns of the file: {}. Pass columns with \"article\" at its place", header.join(" | ")))
        );
    };
    let config = import_settings(&settings, a.map("settings"))?;
    let supplier = match a.str("supplierId") {
        Some(id) => suppliers.iter().find(|s| text_of(&s["id"]) == id),
        None => suppliers.first(),
    };
    let supplier = supplier.ok_or_else(|| bad_args("There is no such supplier").hint(format!("Suppliers: {}", json!(suppliers))))?;
    let first_is_data = a.flag("includeFirstRow");
    let data_rows = (p.total - i64::from(!first_is_data)).max(0) as usize;

    let articles: Vec<String> = p.rows.iter().skip(usize::from(!first_is_data)).filter_map(|r| r.get(article_at)).filter(|s| !s.is_empty()).cloned().collect();
    let known = export(c, &articles, &[ARTICLE]).await?;
    let new: Vec<&String> = articles.iter().filter(|x| !known.contains_key(*x)).collect();
    let columns: Vec<Value> = header.iter().zip(&map).map(|(h, t)| json!([h, t.as_ref().map(|t| &t.label)])).collect();
    let mut out = json!({
        "rows": data_rows, "columns": columns, "settings": config, "supplier": supplier,
        "rowsSeen": articles.len(), "existing": known.len(), "new": new.iter().take(20).collect::<Vec<_>>(), "newCount": new.len(),
    });
    let replaces = replaces_photos(&map, &config);
    if replaces {
        out["warnings"] =
            json!(["The photos of the file replace the old photos of a product, and those are gone forever. With settings.images:imageAppend they stay"]);
    }
    let wide = config.get("missed").is_some_and(|v| text_of(v) != "doNothing");
    let mut blocked = Vec::new();
    if wide && !a.flag("confirmCatalogWide") {
        blocked.push("`missed` changes every product that is not in the file: pass confirmCatalogWide:true".to_string());
    }
    if data_rows > FEW_ROWS && !a.flag("confirm") {
        blocked.push(format!("The file changes up to {data_rows} products, and there is no way back: pass confirm:true"));
    }
    if a.dry() {
        out["dryRun"] = json!(true);
        if !blocked.is_empty() {
            out["blocked"] = json!(blocked);
        }
        return Ok(out);
    }
    if !blocked.is_empty() {
        return Err(needs_confirm(blocked.join(". ")));
    }
    if replaces {
        c.may(Level::DELETE, "Without settings.images:imageAppend the old photos of a product go away forever")?;
    }

    let token = query_encode(&p.token);
    let body = json!({ "settings": {
        "columnSettings": map.iter().map(|t| t.as_ref().map_or(SKIP, |t| t.value.as_str())).collect::<Vec<_>>(),
        "needImportFirstRow": first_is_data,
        "importConfig": config,
    }});
    let supplier_id = query_encode(&text_of(&supplier["id"]));
    c.admin().post_json(format!("{ROOT}/process/begin/?token={token}&supplier_id={supplier_id}"), &body).await?.done("The import did not start")?;
    let steps = a.int("maxSteps").unwrap_or(STEPS).clamp(1, 1000);
    let mut finished = false;
    for _ in 0..steps {
        let r = c.admin().get_json(format!("{ROOT}/process/importProducts/?token={token}&supplier_id={supplier_id}")).await?;
        let r = r.done("The import stopped. A part of the rows can be written")?.response;
        if r["inProcess"] != json!(true) && text_of(&r["inProcess"]) != "1" && text_of(&r["metaStatus"]) != "4" {
            finished = true;
            break;
        }
        tokio::time::sleep(STEP_WAIT).await;
    }
    if !finished {
        out["saved"] = json!(false);
        out["note"] = json!(format!("Not finished after {steps} steps. The store goes on only while asked: run again with a bigger maxSteps"));
        return Ok(out);
    }

    let first = usize::from(!first_is_data);
    let indexes: Vec<usize> = (first..first + data_rows.min(LOG_ROWS)).collect();
    let mut problems = Vec::new();
    let log_url = format!("{ROOT}/result/getLogByIndex/?token={token}");
    for part in indexes.chunks(8) {
        let ask = part.iter().map(|i| {
            let url = log_url.clone();
            async move { c.admin().post_json(url, &json!({ "index": i })).await?.done("No import log") }
        });
        for (i, r) in part.iter().zip(try_join_all(ask).await?) {
            let bad = row_problems(&r.response["info"]);
            if !bad.is_empty() {
                let article = p.rows.get(*i).and_then(|r| r.get(article_at));
                problems.push(json!({ "row": i + 1, "article": article, "messages": bad }));
            }
        }
    }
    let report = c.admin().post_json(format!("{ROOT}/report/exportLogs/?token={token}"), &json!({})).await?;
    out["saved"] = json!(problems.is_empty());
    out["logRowsRead"] = json!(indexes.len());
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    if report.ok() {
        out["report"] = report.response["link"].clone();
    }
    Ok(out)
}

// ---- photos -------------------------------------------------------------

/// The type of a picture by its first bytes, not by its name. The import takes only these three.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    sniff(bytes).map(|(mime, _)| mime).filter(|m| ["image/jpeg", "image/png", "image/gif"].contains(m))
}

fn is_picture_name(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "gif"].contains(&e.to_lowercase().as_str()))
}

/// Reads and checks every file before the first request.
fn read_pictures(files: &[String], dir: Option<&str>) -> Result<Vec<File>> {
    let paths: Vec<PathBuf> = match (files.is_empty(), dir) {
        (false, None) => files.iter().map(PathBuf::from).collect(),
        (true, Some(d)) => {
            if !Path::new(d).is_absolute() {
                return Err(bad_args("dir is an absolute path"));
            }
            let entries = std::fs::read_dir(d).map_err(|e| bad_args(format!("dir {d}: {e}")))?;
            let mut out: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file() && is_picture_name(p)).collect();
            out.sort();
            out
        }
        _ => return Err(bad_args("Pass files or dir, one of them")),
    };
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(bad_args(format!("{} pictures. The limit is 1–{MAX_FILES}", paths.len())));
    }
    let (mut out, mut total): (Vec<File>, u64) = (Vec::new(), 0);
    for path in paths {
        let shown = path.display().to_string();
        let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| bad_args(format!("{shown} has no name")))?.to_string();
        if !path.is_absolute() || !is_picture_name(&path) {
            return Err(bad_args(format!("{shown}: an absolute path of a jpg, png or gif")));
        }
        if out.iter().any(|f| f.filename == name) {
            return Err(bad_args(format!("Two files have the name {name}")));
        }
        let size = std::fs::metadata(&path).map_err(|e| bad_args(format!("{shown}: {e}")))?.len();
        total += size;
        if size > MAX_FILE || total > MAX_TOTAL {
            return Err(bad_args(format!("{shown}: a file is up to 5 MB, all files up to 256 MB")));
        }
        let bytes = std::fs::read(&path).map_err(|e| bad_args(format!("{shown}: {e}")))?;
        let content_type = picture_type(&bytes).ok_or_else(|| bad_args(format!("{shown} is not a jpg, png or gif inside")))?.to_string();
        out.push(File { filename: name, content_type, bytes });
    }
    Ok(out)
}

/// Where the pictures go. The tokens stay here.
struct Pictures {
    project: String,
    cloud: String,
    endpoint: String,
}

async fn picture_service(c: &Ctx) -> Result<Pictures> {
    let v = c.admin().core(Req::get_json(JWT)).await?["metadata"].clone();
    let take = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| unexpected(format!("The panel gave no {k} for photos")));
    Ok(Pictures { project: take("project_jwt")?, cloud: take("cloud_token")?, endpoint: take("aws_endpoint")?.trim_end_matches('/').to_string() })
}

async fn images_call(c: &Ctx, p: &Pictures, path: &str, body: &Value) -> Result<Value> {
    let r = c.admin().ajax(Req::post_json(path, body).header("authorization", format!("Bearer {}", p.project))).await?;
    let good = (200..300).contains(&r.http) && r.body["success"] != json!(false) && r.response["success"] != json!(false);
    if !good {
        return Err(rejected(format!("{path}: HTTP {} {}", r.http, r.message())));
    }
    Ok(r.body)
}

/// The store's answer about one file name.
fn check_entry<'a>(body: &'a Value, name: &str) -> &'a Value {
    [&body["response"]["data"][name], &body["data"][name], &body["payload"]["data"][name], &body["response"][name]]
        .into_iter()
        .find(|v| !v.is_null())
        .unwrap_or(&Value::Null)
}

async fn upload(http: &Http, p: &Pictures, file: &File, at: &Value) -> Result<Value> {
    let mut parts = Multipart::new();
    parts.file("file", file).text("projectUuid", &text_of(&at["projectUuid"])).text("awsKey", &text_of(&at["awsKey"]));
    let req = Req::post_multipart(format!("{}/upload_images/upload-image", p.endpoint), parts).header("authorization", format!("Bearer {}", p.cloud));
    let r = http.send(&req, None).await?;
    let item = r.json().map(|v| v["data"]["items"][0].clone()).filter(|i| i["uri"].is_string());
    item.ok_or_else(|| rejected(format!("The picture service did not take {}: HTTP {}", file.filename, r.status)))
}

/// Uploads one picture and gives what `assign` wants to know about it.
async fn place(http: &Http, p: &Pictures, file: &File, at: &Value) -> Result<Value> {
    let item = upload(http, p, file, at).await?;
    Ok(json!({
        "handler": at["handler"], "param": at["param"], "parent": at["parent"], "uri": item["uri"],
        "width": item["width"], "height": item["height"], "fileSize": item["fileSize"], "sortOrder": at["sortOrder"],
    }))
}

async fn pictures_of(c: &Ctx, articles: &[String]) -> Result<HashMap<String, usize>> {
    let found = export(c, articles, &[ARTICLE, "images"]).await?;
    Ok(found.into_iter().map(|(a, p)| (a, p["images"].as_array().map_or(0, Vec::len))).collect())
}

async fn import_images(c: &Ctx, a: &Args) -> Result<Value> {
    let files = read_pictures(&a.strs("files"), a.str("dir"))?;
    let keep = a.bool("keepExistingGallery").unwrap_or(true);
    let service = picture_service(c).await?;
    let names: Vec<&str> = files.iter().map(|f| f.filename.as_str()).collect();
    let mut checks = Vec::new();
    for part in names.chunks(CHECK_AT_ONCE) {
        let body = images_call(c, &service, "/api/import-images/check", &json!({ "images": part })).await?;
        checks.extend(part.iter().map(|n| check_entry(&body, n).clone()));
    }
    let (ready, refused): (Vec<_>, Vec<_>) = files.iter().zip(&checks).partition(|(_, e)| e["success"] == json!(true));
    let plan: Vec<Value> = ready
        .iter()
        .map(|(f, e)| json!({ "file": f.filename, "product": e["mainTitle"].as_str().map_or_else(|| e["title"].clone(), |t| json!(t)), "gallery": e["param"] }))
        .collect();
    let mut out = json!({ "files": files.len(), "match": plan, "keepExistingGallery": keep });
    if !refused.is_empty() {
        out["refused"] = json!(refused.iter().map(|(f, e)| json!({ "file": f.filename, "why": e["message"] })).collect::<Vec<_>>());
    }
    if !keep && ready.len() > ASSIGN_AT_ONCE {
        return Err(bad_args(format!("Replacing galleries takes up to {ASSIGN_AT_ONCE} photos in one call")));
    }
    if a.dry() || ready.is_empty() {
        out["dryRun"] = json!(a.dry());
        return Ok(out);
    }
    let mut articles: Vec<String> = ready.iter().map(|(f, _)| article_in(&f.filename)).collect();
    articles.sort();
    articles.dedup();
    // Only articles of this store count, so a name with other parts does no harm.
    let found = find_products(c, &articles, &[]).await?;
    let before = pictures_of(c, &articles).await?;

    let http = Http::new(net::client(Duration::from_secs(60))?, &service.endpoint);
    let mut uploaded = Vec::with_capacity(ready.len());
    for part in ready.chunks(UPLOADS_AT_ONCE) {
        uploaded.extend(try_join_all(part.iter().map(|&(f, e)| place(&http, &service, f, e))).await?);
    }
    for part in uploaded.chunks(ASSIGN_AT_ONCE) {
        images_call(c, &service, "/api/import-images/assign", &json!({ "images": part, "cleanGallery": !keep })).await?;
    }
    let after = pictures_of(c, &articles).await?;
    let changed: Vec<Value> = found
        .rows
        .iter()
        .map(|r| r.code.clone().unwrap_or_default())
        .map(|x| json!({ "article": x, "photosBefore": before.get(&x), "photosNow": after.get(&x) }))
        .collect();
    out["uploaded"] = json!(uploaded.len());
    out["saved"] = json!(true);
    if !changed.is_empty() {
        out["products"] = json!(changed);
    }
    Ok(out)
}

/// «ART@gallery_common@2.jpg» is a photo of ART.
fn article_in(filename: &str) -> String {
    let stem = filename.rsplit_once('.').map_or(filename, |(s, _)| s);
    stem.split('@').next().unwrap_or(stem).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response() -> Value {
        json!({ "availableGroups": [{ "name": "Main", "options": [
            { "label": "Артикул", "value": "article", "translations": ["SKU"] },
            { "label": "Цена", "value": "{\"id\":1}", "translations": ["Ціна", "Price"] },
        ]}]})
    }

    #[test]
    fn a_column_goes_by_its_whole_name() {
        let t = targets(&response());
        let header: Vec<String> = ["sku", "Ціна", "Ціна опт"].map(String::from).to_vec();
        let m = mapping(&t, &header, None).unwrap();
        assert_eq!(m.iter().map(|x| x.as_ref().map(|x| x.value.as_str())).collect::<Vec<_>>(), [Some("article"), Some("{\"id\":1}"), None]);
        assert!(mapping(&t, &header, Some(&[json!("article"), json!("SKU"), json!(null)])).is_err());
        assert!(mapping(&t, &header, Some(&[json!("article")])).is_err());
        assert_eq!(mapping(&t, &header, Some(&[json!("article"), json!(null), json!("price")])).unwrap()[2].as_ref().unwrap().label, "Цена");
        assert_eq!(rows_of(&json!("[[\"a\",1]]")), [["a", "1"]]);
    }

    #[test]
    fn a_column_with_photos_replaces_the_old_ones_unless_the_settings_keep_them() {
        let to = |value: &str| Some(Target { group: String::new(), label: String::new(), value: value.into(), names: Vec::new() });
        let photos = [to("article"), None, to(r#"{"id":4512,"language":null,"type":"gallery"}"#)];
        let config = |images: &str| json!({ "images": images }).as_object().unwrap().clone();
        assert!(replaces_photos(&photos, &config("imageOverride")) && replaces_photos(&photos, &Map::new()));
        assert!(!replaces_photos(&photos, &config("imageAppend")) && !replaces_photos(&photos[..2], &config("imageOverride")));
    }

    #[test]
    fn settings_take_only_values_of_the_store() {
        let s = [json!({ "systemName": "exist", "defaultValue": "doNothing", "options": [{ "value": "doNothing" }, { "value": "removeFromList" }] })];
        let w = json!({ "exist": "removeFromList" });
        assert_eq!(import_settings(&s, w.as_object()).unwrap()["exist"], "removeFromList");
        assert!(import_settings(&s, json!({ "exist": "delete" }).as_object()).is_err());
        assert_eq!(row_problems(&json!([{ "code": 0 }, { "code": 7, "message": "no category" }])).len(), 1);
    }

    #[test]
    fn a_picture_is_known_by_its_bytes() {
        assert_eq!(picture_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(picture_type(b"<html>"), None);
        assert_eq!(article_in("AB-1@gallery_common@2.jpg"), "AB-1");
        assert!(read_pictures(&["relative.jpg".into()], None).is_err());
    }
}
