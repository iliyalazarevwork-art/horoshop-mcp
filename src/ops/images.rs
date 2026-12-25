//! Pictures and files for the panel: read them, check them, upload them.

use super::{Ctx, Op};
use crate::access::{Level, Section};
use crate::admin::edit::Target;
use crate::admin::edit::plan;
use crate::admin::kinds;
use crate::admin::session::CHECKCODE;
use crate::admin::{Edit, Form};
use crate::error::{Result, bad_args, not_found, rejected, unexpected};
use crate::net::{File, Multipart, Req};
use crate::op;
use crate::schema::{Args, DRY, T, opt};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

const GROUP: &str = "content";
const LIMIT: usize = 10 * 1024 * 1024;
const SETTINGS: &str = "/adminLegacy/utils/site_settings.php";
const BROWSER: &str = "/adminLegacy/upload/kcfinder";

/// Where the bytes come from. Every content operation with a picture takes these.
pub const SOURCE: &[crate::schema::Param] = &[
    opt("path", T::Str, "Absolute path of a local file"),
    opt("url", T::Str, "An https address or a data: URI"),
    opt("base64", T::Str, "The bytes"),
    opt("filename", T::Str, "Default: from the path or the address"),
    opt("contentType", T::Str, "Default: from the bytes"),
];

const TARGETS: &[&str] = &[
    "header_logo", "footer_logo", "print_logo", "mobile_logo", "og_image", "favicon", "watermark", "category_cover", "brand_logo", "benefit_image",
    "color_icon", "filter_color_icon", "payment_icon", "admin_avatar", "customer_avatar", "service_file",
];

/// The record kind (empty: the general settings) and the field of each target.
fn destination(target: &str) -> (&'static str, &'static str) {
    match target {
        "header_logo" => ("", "extra[header_logo_image]"),
        "footer_logo" => ("", "extra[footer_logo_image]"),
        "print_logo" => ("", "extra[print_logo_image]"),
        "mobile_logo" => ("", "extra[mobile_logo]"),
        "og_image" => ("", "extra[og_image_main]"),
        "favicon" => ("", "extra[favicon]"),
        "watermark" => ("", "extra[watermark]"),
        "category_cover" => ("pages", "extra[image]"),
        "brand_logo" => ("brands", "names[logo]"),
        "benefit_image" => ("benefits", "names[image]"),
        "color_icon" => ("colors", "names[icon]"),
        "filter_color_icon" => ("filter_colors", "names[icon]"),
        "payment_icon" => ("payment_methods", "payment_type[icon]"),
        "admin_avatar" => ("admins", "names[avatar]"),
        "customer_avatar" => ("customers", "names[avatar]"),
        _ => ("external_service_files", "names[file][files][0]"),
    }
}

pub const OPS: &[Op] = &[op!(Write "horoshop_admin_upload_image", "Upload a picture",
    "Without target/field: puts a picture in the file library and gives its url for page texts. With target, or entity+id+field: fills that file field of a record or of the settings. remove:true clears it (library: needs filename). A replaced file is saved on disk first.",
    "завантажити картинку фото логотип фавікон обкладинка загрузить картинку изображение обложка",
    [
        opt("target", T::Enum(TARGETS), "A named field. category_cover and record fields need id"),
        opt("entity", T::Id, "With `field`: the kind of record"),
        opt("field", T::Str, "With `entity` and `id`: the exact name of a file input"),
        opt("id", T::Id, "Record or category id"),
        opt("path", T::Str, "Absolute path of a local file"),
        opt("url", T::Str, "An https address or a data: URI"),
        opt("base64", T::Str, "The bytes"),
        opt("filename", T::Str, "Default: from the path or the address"),
        opt("contentType", T::Str, "Default: from the bytes"),
        opt("remove", T::Bool, "Delete instead of upload. Needs the access full"),
        DRY,
    ],
    upload)
.reach(section_of, Section::EACH)
.need(|a| if a.flag("remove") { Level::DELETE } else { Level::WRITE_ONLY }, Level::FULL)];

/// The picture of a brand is a product matter, the logo is a setting of the store.
fn section_of(a: &Args) -> Result<&'static [Section]> {
    let entity = match (a.str("field"), a.str("target")) {
        (Some(_), _) => a.need("entity")?,
        (None, Some(target)) => destination(target).0,
        (None, None) => return Ok(&[Section::Content]),
    };
    if entity.is_empty() { Ok(&[Section::Settings]) } else { kinds::find(entity).map(|k| a.str("id").map_or(k.sections, |id| k.sections_of(id))) }
}

/// The type and the extension by the first bytes.
pub fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    const SIGNS: &[(&[u8], &str, &str)] = &[
        (b"\x89PNG", "image/png", "png"),
        (b"\xff\xd8\xff", "image/jpeg", "jpg"),
        (b"GIF8", "image/gif", "gif"),
        (b"BM", "image/bmp", "bmp"),
        (b"\0\0\x01\0", "image/x-icon", "ico"),
    ];
    if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(300)]).to_lowercase();
    let head = head.trim_start();
    if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
        return Some(("image/svg+xml", "svg"));
    }
    SIGNS.iter().find(|(sign, ..)| b.starts_with(sign)).map(|(_, mime, ext)| (*mime, *ext))
}

/// Width and height, from the first bytes of a picture.
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    let sum = |bytes: &mut dyn Iterator<Item = &u8>| bytes.fold(0u32, |n, x| (n << 8) | u32::from(*x));
    let big = |at: usize, n: usize| Some(sum(&mut b.get(at..at + n)?.iter()));
    let little = |at: usize, n: usize| Some(sum(&mut b.get(at..at + n)?.iter().rev()));
    match sniff(b)?.1 {
        "png" => Some((big(16, 4)?, big(20, 4)?)),
        "gif" => Some((little(6, 2)?, little(8, 2)?)),
        "webp" => match b.get(12..16)? {
            b"VP8X" => Some((little(24, 3)? + 1, little(27, 3)? + 1)),
            b"VP8L" => little(21, 4).map(|n| ((n & 0x3fff) + 1, ((n >> 14) & 0x3fff) + 1)),
            _ => Some((little(26, 2)? & 0x3fff, little(28, 2)? & 0x3fff)),
        },
        "jpg" => {
            let mut at = 2;
            // A JPEG is a row of blocks, and one of them has the size.
            loop {
                match big(at, 2)? {
                    0xffff => at += 1,
                    0xffc4 | 0xffc8 | 0xffcc => at += 2 + big(at + 2, 2)? as usize,
                    0xffc0..=0xffcf => return Some((big(at + 7, 2)?, big(at + 5, 2)?)),
                    0xff01..=0xfffe => at += 2 + big(at + 2, 2)? as usize,
                    _ => return None,
                }
            }
        }
        _ => None,
    }
}

fn decode(text: &str) -> Result<Vec<u8>> {
    let body = match text.strip_prefix("data:") {
        Some(rest) => rest.split_once(";base64,").ok_or_else(|| bad_args("A data: URI must be base64"))?.1,
        None => text,
    };
    let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    STANDARD.decode(clean).map_err(|e| bad_args(format!("Not base64: {e}")))
}

fn too_big(n: u64) -> Result<()> {
    if n > LIMIT as u64 { Err(bad_args(format!("The file has {n} bytes, the limit is {LIMIT}"))) } else { Ok(()) }
}

fn read_local(path: &str) -> Result<Vec<u8>> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return Err(bad_args("path is an absolute path"));
    }
    let meta = std::fs::metadata(p).map_err(|e| bad_args(format!("Cannot read {path}: {e}")))?;
    if !meta.is_file() {
        return Err(bad_args(format!("{path} is not a file")));
    }
    too_big(meta.len())?;
    std::fs::read(p).map_err(|e| bad_args(format!("Cannot read {path}: {e}")))
}

async fn fetch(c: &Ctx, url: &str) -> Result<Vec<u8>> {
    if url.starts_with("data:") {
        return decode(url);
    }
    if !url.starts_with("https://") {
        return Err(bad_args("url is an https address or a data: URI"));
    }
    let r = c.store().http.send(&Req::get(url), None).await?;
    if !r.ok() {
        return Err(bad_args(format!("The picture address answered HTTP {}", r.status)));
    }
    Ok(r.body)
}

fn name_of(wanted: Option<&str>, source: Option<&str>, stem: &str, ext: &str) -> String {
    let base = |s: &str| s.split(['?', '#']).next().unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("").to_string();
    let raw = wanted.map(base).or_else(|| source.map(base)).unwrap_or_default();
    let raw: String = raw.chars().filter(|c| !c.is_control() && *c != '"').collect();
    match raw.rsplit_once('.') {
        _ if raw.is_empty() => format!("{stem}.{ext}"),
        Some((s, _)) if !s.is_empty() => format!("{s}.{ext}"),
        _ => format!("{raw}.{ext}"),
    }
}

/// Reads the file that the call names. A picture must start like a picture.
/// `any` is for the verification files of external services.
pub async fn load(c: &Ctx, a: &Args, stem: &str, any: bool) -> Result<File> {
    let (path, url, b64) = (a.str("path"), a.str("url"), a.str("base64"));
    let bytes = match (path, url, b64) {
        (Some(p), None, None) => {
            // Without this check any local file could leave the computer.
            if any && ![".txt", ".html", ".xml"].iter().any(|e| p.to_lowercase().ends_with(e)) {
                return Err(bad_args("A verification file by path ends with .txt, .html or .xml"));
            }
            read_local(p)?
        }
        (None, Some(u), None) => fetch(c, u).await?,
        (None, None, Some(b)) => decode(b)?,
        _ => return Err(bad_args("Give one of path, url or base64")),
    };
    too_big(bytes.len() as u64)?;
    if bytes.is_empty() {
        return Err(bad_args("The file is empty"));
    }
    let source = path.or_else(|| url.filter(|u| !u.starts_with("data:")));
    let (mime, filename) = match sniff(&bytes) {
        Some((mime, ext)) => (mime, name_of(a.str("filename"), source, stem, ext)),
        None if any => ("text/plain", a.str("filename").or(source.and_then(|s| s.rsplit('/').next())).unwrap_or("verification.txt").to_string()),
        None => return Err(bad_args("This is not a picture (PNG, JPEG, GIF, WEBP, BMP, ICO or SVG)")),
    };
    Ok(File { filename, content_type: a.str("contentType").unwrap_or(mime).to_string(), bytes })
}

pub fn about_file(f: &File) -> Value {
    let mut v = json!({ "filename": f.filename, "contentType": f.content_type, "bytes": f.bytes.len() });
    if let Some((width, height)) = size(&f.bytes) {
        v["size"] = json!(format!("{width}x{height}"));
    }
    v
}

/// The stored value of a file field: empty when there is no picture.
pub fn stored(form: &Form, base: &str) -> String {
    form.get(&format!("{base}[value]")).unwrap_or("").to_string()
}

/// True when the store serves a real picture at this path.
pub async fn serves(c: &Ctx, path: &str) -> bool {
    let r = c.store().http.send(&Req::get(path), None).await;
    r.is_ok_and(|r| r.ok() && sniff(&r.body).is_some())
}

async fn upload(c: &Ctx, a: &Args) -> Result<Value> {
    match (a.str("target"), a.str("field")) {
        (Some(_), Some(_)) => Err(bad_args("Give target or entity+field, not both")),
        (None, None) if a.flag("remove") => library_delete(c, a).await,
        (None, None) => library_upload(c, a).await,
        _ => field_upload(c, a).await,
    }
}

/// The file field of one record.
struct Slot {
    target: Target,
    /// `extra[image]`: the file is `…[file]`, the stored path `…[value]`.
    base: String,
    input: String,
    record: String,
    hold: Vec<String>,
}

async fn slot(c: &Ctx, a: &Args) -> Result<(Slot, Form)> {
    let custom = a.str("field");
    let (entity, base) = match custom {
        Some(f) => {
            let e = a.str("entity").ok_or_else(|| bad_args("`field` needs `entity` and `id`"))?;
            (e, f.rsplit_once('[').map_or(f, |(b, _)| b))
        }
        None => destination(a.need("target")?),
    };
    let (target, record, hold) = if entity.is_empty() {
        (Target { url: Some(SETTINGS.into()), ..Target::default() }, "1".to_string(), Vec::new())
    } else {
        let kind = kinds::find(entity)?;
        let id = a.str("id").ok_or_else(|| bad_args("This field needs the `id` of the record"))?;
        (c.admin().target(kind, id, None).await?, id.to_string(), kind.hold.iter().map(|h| h.to_string()).collect())
    };
    let form = c.admin().form(&target).await?;
    let mut base = base.to_string();
    // A category with its own template keeps the block in `extra_parent`.
    if a.str("target") == Some("category_cover") && form.knows("extra_parent[image][file]") {
        base = "extra_parent[image]".into();
    }
    let input = custom.map_or_else(|| format!("{base}[file]"), String::from);
    if !form.files.contains(&input) {
        return Err(not_found(format!("This record has no file field {input}")).hint(format!("Its file fields: {}", form.files.join(", "))));
    }
    Ok((Slot { target, base, input, record, hold }, form))
}

/// Keeps a copy of the picture that an upload replaces: the store does not keep it.
async fn backup(c: &Ctx, path: &str) -> Result<String> {
    let r = c.store().http.send(&Req::get(path), None).await?;
    let name = path.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("file");
    let dir = c.store().dir.join("replaced");
    let file = dir.join(name);
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, &r.body)).map_err(|e| unexpected(format!("Cannot keep a copy of {path}: {e}")))?;
    Ok(file.display().to_string())
}

async fn field_upload(c: &Ctx, a: &Args) -> Result<Value> {
    let (s, mut form) = slot(c, a).await?;
    let before = stored(&form, &s.base);
    let mut out = json!({ "field": s.input, "current": if before.is_empty() { Value::Null } else { json!(before) }, "dryRun": a.dry() });
    if a.flag("remove") {
        return remove(c, a, &s, &form, out).await;
    }
    let file = load(c, a, a.str("target").unwrap_or("upload"), a.str("target") == Some("service_file")).await?;
    out["file"] = about_file(&file);
    if a.dry() {
        return Ok(out);
    }
    if !before.is_empty() && !before.starts_with("data:") {
        out["previousCopy"] = json!(backup(c, &before).await?);
    }
    let edit = Edit { files: vec![(s.input.clone(), file)], hold: s.hold.clone(), ..Edit::default() };
    plan(&mut form, &edit)?;
    c.admin().submit(&form, &edit.files).await?;
    let after = c.admin().form(&s.target).await?;
    if !after.knows(&format!("{}[value]", s.base)) {
        out["saved"] = json!(true);
        out["notVisible"] = json!("The panel does not show the stored file. Check it on the storefront");
        return Ok(out);
    }
    let now = stored(&after, &s.base);
    if now.is_empty() || (now == before && !serves(c, &now).await) {
        return Err(rejected("The store did not keep the picture").hint("Try a PNG or a JPEG"));
    }
    if !serves(c, &now).await {
        return Err(rejected(format!("The record points at {now}, but the store does not serve a picture there"))
            .hint("Upload a valid PNG or JPEG, or call with remove:true"));
    }
    out["saved"] = json!(true);
    out["value"] = json!(now);
    Ok(out)
}

async fn remove(c: &Ctx, a: &Args, s: &Slot, form: &Form, mut out: Value) -> Result<Value> {
    let Some(param) = form.get(&format!("{}[id]", s.base)).filter(|p| !p.is_empty()) else {
        return Err(bad_args("This file field cannot be cleared: it has no id. Upload another file instead"));
    };
    if a.dry() {
        out["remove"] = json!(true);
        return Ok(out);
    }
    let was = stored(form, &s.base);
    if !was.is_empty() && !was.starts_with("data:") {
        out["previousCopy"] = json!(backup(c, &was).await?);
    }
    let fields = [("load", "removeImage"), ("id", s.record.as_str()), ("param", param), ("checkcode", CHECKCODE)];
    c.admin().post_form("/adminLegacy/js/lookup.php", &fields).await?;
    let now = stored(&c.admin().form(&s.target).await?, &s.base);
    if !now.is_empty() {
        return Err(rejected(format!("The store still has the picture {now}")));
    }
    out["removed"] = json!(true);
    Ok(out)
}

const FOLDER: &str = "/content/uploads/images";

/// The names of the files of the library.
async fn library(c: &Ctx) -> Result<Vec<String>> {
    let r = c.admin().post_form(format!("{BROWSER}/browse.php?type=images&act=chDir"), &[("dir", "images")]).await?;
    let Some(files) = r.body["files"].as_array() else {
        return Err(unexpected("The file library did not give its files"));
    };
    Ok(files.iter().filter_map(|f| f["name"].as_str().map(String::from)).collect())
}

async fn library_upload(c: &Ctx, a: &Args) -> Result<Value> {
    let file = load(c, a, "picture", false).await?;
    if a.dry() {
        return Ok(json!({ "dryRun": true, "library": "images", "file": about_file(&file) }));
    }
    c.admin().warm_up().await?;
    let before = library(c).await?;
    let mut m = Multipart::new();
    m.file("upload", &file);
    let r = c.admin().send(Req::post_multipart(format!("{BROWSER}/upload.php?type=images"), m)).await?;
    // The answer is often empty, and the library renames a name that is taken: the list tells the truth.
    let Some(filename) = library(c).await?.into_iter().find(|n| !before.contains(n)) else {
        return Err(rejected(format!("The file library did not take the picture: HTTP {} {}", r.status, crate::html::text(&r.text()))));
    };
    let path = format!("{FOLDER}/{filename}");
    if !serves(c, &path).await {
        return Err(rejected(format!("The library has {filename}, but no picture is at {path}")));
    }
    Ok(json!({ "uploaded": true, "url": format!("{}{path}", c.store().http.base()), "filename": filename, "bytes": file.bytes.len() }))
}

async fn library_delete(c: &Ctx, a: &Args) -> Result<Value> {
    let from_url = a.str("url").and_then(|u| u.rsplit('/').next());
    let name = a.str("filename").or(from_url).filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && *n != "..");
    let name = name.ok_or_else(|| bad_args("remove in the library needs `filename`, the name of the file without folders"))?;
    if a.dry() {
        return Ok(json!({ "dryRun": true, "remove": name, "library": "images" }));
    }
    c.admin().warm_up().await?;
    if !library(c).await?.iter().any(|n| n == name) {
        return Err(not_found(format!("The library has no file {name}")));
    }
    let fields = [("dir", "images"), ("file", name)];
    let r = c.admin().post_form(format!("{BROWSER}/browse.php?type=images&act=delete"), &fields).await?;
    if r.http >= 400 || r.body.get("error").is_some() {
        return Err(rejected(format!("The library did not delete {name}: {}", crate::html::text(&r.text))));
    }
    if library(c).await?.iter().any(|n| n == name) {
        return Err(rejected(format!("The library still has {name}")));
    }
    Ok(json!({ "removed": name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n").unwrap().1, "png");
        assert_eq!(sniff(b"\xff\xd8\xff\xe0").unwrap().0, "image/jpeg");
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().1, "webp");
        assert_eq!(sniff(b"<?xml version=\"1.0\"?><svg></svg>").unwrap().1, "svg");
        assert!(sniff(b"<!DOCTYPE html><svg>").is_none() && sniff(b"{\"a\":1}").is_none());
    }

    #[test]
    fn the_size_of_a_picture_is_in_its_first_bytes() {
        // The beginnings of real files, 48x20: PNG, GIF and the three kinds of WEBP.
        let files = [
            "iVBORw0KGgoAAAANSUhEUgAAADAAAAAUCAIAAABEXSnwAAAACXBIWXMAAAAB",
            "R0lGODlhMAAUAPcfMQAAACQAAEgAAGwA",
            "UklGRkoAAABXRUJQVlA4ID4AAABQAwCdASowABQAPtFmrFCo",
            "UklGRhwAAABXRUJQVlA4TA8AAAAvL8AEAAcQ9Y/+ByKi/wEA",
            "UklGRnAAAABXRUJQVlA4WAoAAAAQAAAALwAAEwAAQUxQSAoA",
        ];
        for f in files {
            assert_eq!(size(&STANDARD.decode(f).unwrap()), Some((48, 20)), "{f}");
        }
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xdb\0\x03a\xff\xff\xc2\0\x11\x08\x00\x14\x00\x30\x03";
        assert_eq!(size(jpeg), Some((48, 20)), "the block with the size is not the first one");
        assert!(size(&jpeg[..20]).is_none() && size(b"\xff\xd8\xff\0").is_none() && size(b"<svg>").is_none());
    }

    #[test]
    fn names_and_sources_are_safe() {
        assert_eq!(name_of(Some("../../etc/x.php"), None, "s", "png"), "x.png");
        assert_eq!(name_of(None, Some("https://a.ua/p/Фото 1.jpeg?v=2"), "s", "jpg"), "Фото 1.jpg");
        assert_eq!(name_of(None, None, "banner", "png"), "banner.png");
        assert_eq!(decode("data:image/png;base64,iVBO Rw==").unwrap(), b"\x89PNG");
        assert!(decode("!!").is_err());
        assert!(read_local("relative.png").is_err());
    }
}
