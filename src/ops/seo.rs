//! robots.txt and the sitemap of a store.

use super::{Ctx, Op};
use crate::error::{Result, rejected, unexpected};
use crate::net::Req;
use crate::op;
use crate::schema::Args;
use futures_util::future::try_join_all;
use serde_json::{Value, json};

const GROUP: &str = "seo";

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_robots_get", "Read robots.txt", "The robots.txt that search engines get. Horoshop makes it itself, nobody can edit it.",
        "robots індексація индексация роботи заборона", [], robots),
    op!(Read "horoshop_admin_sitemap_status", "Read the sitemap", "The parts of sitemap.xml: how many addresses each one has and when it was made.",
        "карта сайту sitemap мапа индексация", [], status),
    op!(Write "horoshop_admin_sitemap_regenerate", "Make the sitemap again", "Asks Horoshop to build sitemap.xml now, for example after an import of products. Changes no data.",
        "карта сайту sitemap оновити обновить згенерувати", [], regenerate),
];

/// A file of the storefront as text. A browser check is not a file.
async fn file(c: &Ctx, path: &str) -> Result<String> {
    let r = c.admin().send(Req::get(path)).await?;
    let text = r.text().into_owned();
    if text.contains("defaultHash") && text.len() < 2000 {
        return Err(rejected("The store asks for a browser check before it gives this page").hint("Open the store in a browser and try again later"));
    }
    if r.ok() { Ok(text) } else { Err(unexpected(format!("{path} answered HTTP {}", r.status))) }
}

/// The sitemap lines and a sign that the whole store is closed for search engines.
fn read_robots(text: &str) -> Value {
    let values = |key: &str| {
        let of = move |l: &str| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map(|(_, v)| v.trim().to_string());
        text.lines().filter_map(of).collect::<Vec<_>>()
    };
    let closed = values("disallow").iter().any(|v| matches!(v.as_str(), "/" | "*" | "/*")) && values("allow").is_empty();
    let mut out = json!({ "robots": text, "sitemaps": values("sitemap") });
    if closed {
        out["warning"] = json!("The whole store is closed for search engines");
    }
    out
}

async fn robots(c: &Ctx, _: &Args) -> Result<Value> {
    let text = file(c, "/robots.txt").await?;
    if !text.to_lowercase().contains("user-agent") {
        return Err(unexpected("The store gave no robots.txt"));
    }
    Ok(read_robots(&text))
}

/// The texts of a tag: `<loc>…</loc>`.
fn texts<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    xml.split(open.as_str()).skip(1).filter_map(|p| p.split(close.as_str()).next()).map(str::trim).collect()
}

fn count(xml: &str) -> usize {
    xml.matches("<url>").count() + xml.matches("<url ").count()
}

async fn read(c: &Ctx) -> Result<Value> {
    let xml = file(c, "/sitemap.xml").await?;
    if !xml.contains("<sitemapindex") {
        if !xml.contains("<urlset") {
            return Err(unexpected("The store gave no sitemap.xml"));
        }
        return Ok(json!({ "urls": count(&xml), "parts": [] }));
    }
    let blocks: Vec<(&str, Option<&str>)> =
        xml.split("<sitemap>").skip(1).filter_map(|b| Some((*texts(b, "loc").first()?, texts(b, "lastmod").first().copied()))).collect();
    let base = c.store().http.base();
    let sizes = try_join_all(blocks.iter().map(|(loc, _)| async move {
        let path = loc.strip_prefix(base).unwrap_or(loc);
        file(c, path).await.map(|x| count(&x))
    }))
    .await?;
    let parts: Vec<Value> = blocks.iter().zip(&sizes).map(|((loc, at), n)| json!({ "url": loc, "urls": n, "made": at })).collect();
    Ok(json!({ "urls": sizes.iter().sum::<usize>(), "parts": parts }))
}

async fn status(c: &Ctx, _: &Args) -> Result<Value> {
    read(c).await
}

async fn regenerate(c: &Ctx, _: &Args) -> Result<Value> {
    let before = read(c).await.ok();
    let r = c.admin().send(Req::get("/adminLegacy/utils/sitemap.php?create")).await?;
    if r.status >= 400 {
        return Err(rejected(format!("The panel did not build the sitemap: HTTP {}", r.status)));
    }
    let after = read(c).await?;
    Ok(json!({ "done": true, "urlsBefore": before.map(|b| b["urls"].clone()), "urls": after["urls"], "parts": after["parts"] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_store_is_seen() {
        let v = read_robots("User-agent: *\n    Disallow: *\n    Sitemap: https://a.ua/sitemap.xml\n");
        assert_eq!(v["sitemaps"], json!(["https://a.ua/sitemap.xml"]));
        assert!(v["warning"].is_string());
        assert!(read_robots("User-agent: *\nDisallow: /cart/\nAllow: /")["warning"].is_null());
    }

    #[test]
    fn a_sitemap_is_counted() {
        let xml = "<urlset><url><loc> https://a.ua/ </loc></url><url><loc>https://a.ua/b/</loc></url></urlset>";
        assert_eq!((count(xml), texts(xml, "loc")), (2, vec!["https://a.ua/", "https://a.ua/b/"]));
    }
}
