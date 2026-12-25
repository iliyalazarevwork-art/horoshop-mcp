//! The addresses of a store: what each page answers to, and the old addresses that
//! lead to it with a 301.

use super::grid::Row;
use super::list::Query;
use super::session::{Admin, Ajax};
use crate::error::{Error, Kind, Result, bad_args, rejected};
use crate::html;
use crate::net::body::percent_decode;
use crate::net::{Req, Resp};
use crate::schema::text_of;
use serde_json::{Value, json};
use std::time::Duration;

const TABLE: u32 = 395;
const LIST: &str = "/adminLegacy/utils/p_url_history.php";
const WIDGET: &str = "/_widget/p_url_history";
const FACT: &str = "addresses";
/// The table is big, so two questions in a row use one walk.
const FRESH: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Old {
    pub id: String,
    pub from: String,
}

/// A page, a product, a brand… with the address that buyers see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The section: 4 pages, 17 products, 172 blog, 349 brands, 364 filter presets.
    pub handler: String,
    pub record: String,
    /// `/katalog/`
    pub url: String,
    pub section: String,
    pub title: String,
    pub old: Vec<Old>,
}

/// What a visitor gets at an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub status: u16,
    /// The next address, for a redirect. A path when it is on this store.
    pub to: Option<String>,
}

impl Visit {
    pub fn live(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// For an answer, when the storefront did not show its page.
pub const BROWSER_ONLY: &str = "The store asks for a browser check, so the page was not seen. Open it in a browser";

/// The short page that a store gives to a program that it does not know.
pub fn browser_check(r: &Resp) -> bool {
    r.body.len() < 2000 && r.text().contains("defaultHash")
}

/// Two addresses that the store takes as one: letters of any case are the same.
pub fn key(url: &str) -> String {
    url.to_lowercase()
}

/// The same without the last slash, for texts that people type.
pub fn loose(url: &str) -> String {
    let (path, query) = url.split_once('?').map_or((url, None), |(p, q)| (p, Some(q)));
    let path = path.trim_end_matches('/').to_lowercase();
    query.map_or(path.clone(), |q| format!("{path}?{q}"))
}

fn address(row: &Row) -> Option<Address> {
    let source = row.source.as_deref()?;
    let holder = html::tags(source).find(|t| t.raw_attr("data-record").is_some())?;
    let old = html::tags(source)
        .filter(|t| t.opens("input") && t.has_class("j-input"))
        .filter_map(|t| Some(Old { id: t.attr("data-id")?.into_owned(), from: t.attr("value")?.into_owned() }))
        .filter(|o| o.id != "0")
        .collect();
    // The screen has its own fixed columns: old addresses, address, suffix, section, title.
    let cell = |n: usize| row.cells.get(n).cloned().unwrap_or_default();
    let text = |name: &str| holder.attr(name).map(|v| v.into_owned()).unwrap_or_default();
    Some(Address { handler: text("data-handler"), record: text("data-record"), url: format!("{}{}", cell(1), cell(2)), section: cell(3), title: cell(4), old })
}

fn pack(all: &[Address]) -> Value {
    let old = |a: &Address| a.old.iter().map(|o| json!([o.id, o.from])).collect::<Vec<_>>();
    json!(all.iter().map(|a| json!([a.handler, a.record, a.url, a.section, a.title, old(a)])).collect::<Vec<_>>())
}

fn unpack(v: &Value) -> Vec<Address> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let read = |a: &Value| Address {
        handler: text_of(&a[0]),
        record: text_of(&a[1]),
        url: text_of(&a[2]),
        section: text_of(&a[3]),
        title: text_of(&a[4]),
        old: list(&a[5]).iter().map(|o| Old { id: text_of(&o[0]), from: text_of(&o[1]) }).collect(),
    };
    list(v).iter().map(read).collect()
}

/// `https://shop.ua/a/` → `/a/`. Another host stays as it is.
fn local(base: &str, location: &str) -> String {
    let host = |u: &str| u.split_once("://").map_or(u, |(_, h)| h).to_string();
    let rest = host(location);
    match rest.strip_prefix(&host(base)) {
        Some("") => "/".into(),
        Some(path) if path.starts_with(['/', '?']) => path.to_string(),
        _ => location.to_string(),
    }
}

/// An address that a person wrote, as the store keeps it: a path with the first slash.
/// The store compares decoded text, so `%D0%B0` becomes a letter.
pub fn as_path(base: &str, input: &str) -> Result<String> {
    let t = input.trim();
    let t = if t.contains("://") {
        let p = local(base, t);
        if p.contains("://") {
            return Err(bad_args(format!("«{t}» is not an address of this store")).hint("The store redirects only its own addresses to its own pages"));
        }
        p
    } else {
        t.to_string()
    };
    let t = t.split('#').next().unwrap_or("");
    if t.is_empty() {
        return Err(bad_args("The address is empty"));
    }
    let (path, query) = t.split_once('?').map_or((t, None), |(p, q)| (p, Some(q)));
    let path = format!("/{}", percent_decode(path).trim_start_matches('/'));
    Ok(query.map_or(path.clone(), |q| format!("{path}?{q}")))
}

impl Admin {
    /// Every address of the store. `fresh` skips the copy of the last minute.
    pub async fn addresses(&self, fresh: bool) -> Result<Vec<Address>> {
        if fresh {
            self.memo.forget(FACT);
        }
        let ask = async {
            let l = self.list(&Query { handler: TABLE, url: Some(LIST.into()), ..Query::default() }).await?;
            if l.missing > 0 {
                return Err(
                    Error::new(Kind::UnexpectedPage, format!("The table of addresses came without {} of {} rows", l.missing, l.total)).hint("Repeat the call")
                );
            }
            Ok(pack(&l.rows.iter().filter_map(address).collect::<Vec<_>>()))
        };
        Ok(unpack(&self.memo.fact(FACT, FRESH, ask).await?))
    }

    /// The rows with this text in the address: one request, the store filters.
    pub async fn addresses_like(&self, path: &str) -> Result<Vec<Address>> {
        let text = path.split('?').next().unwrap_or("").trim_end_matches('/');
        if text.is_empty() {
            return self.addresses(false).await;
        }
        let q = Query { handler: TABLE, url: Some(LIST.into()), limit: Some(160), ..Query::default() }.text("input:0", text);
        Ok(self.list(&q).await?.rows.iter().filter_map(address).collect())
    }

    /// What a buyer gets. The panel user can see more than a buyer, so the first request goes
    /// without the session. A store that asks strangers for a browser check answers the panel user.
    pub async fn as_buyer(&self, req: Req) -> Result<Option<Resp>> {
        let r = self.http.send(&req, None).await?;
        if !browser_check(&r) {
            return Ok(Some(r));
        }
        let r = self.send(req).await?;
        Ok((!browser_check(&r)).then_some(r))
    }

    /// What a visitor gets at this address, without the next step of a redirect.
    /// None: the store asks for a browser check, and a program does not pass it.
    pub async fn visit(&self, path: &str) -> Result<Option<Visit>> {
        let r = self.send(Req::get(path).follow(false)).await?;
        if browser_check(&r) {
            return Ok(None);
        }
        Ok(Some(Visit { status: r.status, to: r.location().map(|l| local(self.http.base(), l)) }))
    }

    /// True when the table has this redirect. One request: the row of the page has its
    /// old addresses.
    pub async fn has_redirect(&self, from: &str, to: &Address) -> Result<bool> {
        self.memo.forget(FACT);
        let rows = self.addresses_like(&to.url).await?;
        Ok(rows.iter().any(|a| a.url == to.url && a.old.iter().any(|o| key(&o.from) == key(from))))
    }

    /// Adds a 301. The widget can lose a request, so after a lost answer the store
    /// itself says whether the redirect is there.
    pub async fn redirect_add(&self, from: &str, to: &Address) -> Result<Option<String>> {
        let fields = [("handler", to.handler.as_str()), ("record", to.record.as_str()), ("uri", from)];
        let mut n = 1;
        loop {
            let r = self.widget(&format!("{WIDGET}/create/"), &fields, false).await?;
            if !r.lost() {
                self.memo.forget(FACT);
                let id = r.done(&format!("The redirect from «{from}»"))?.response["history_id"].clone();
                return Ok(Some(text_of(&id)).filter(|i| !i.is_empty()));
            }
            self.forget_csrf();
            if self.has_redirect(from, to).await.unwrap_or(false) {
                return Ok(None);
            }
            if n >= self.opts.widget_retry {
                return Err(rejected(format!("The store did not take the redirect from «{from}»: {}", r.message())));
            }
            tokio::time::sleep(Duration::from_millis(400 * n as u64)).await;
            n += 1;
        }
    }

    /// Changes the old address of a redirect. Its id stays.
    pub async fn redirect_move(&self, id: &str, from: &str) -> Result<()> {
        let r = self.widget(&format!("{WIDGET}/update/"), &[("id", id), ("uri", from)], true).await?;
        self.memo.forget(FACT);
        if r.status == "WARNING" || !r.response["oldUri"].is_null() {
            return Err(rejected(format!("The store kept the old address «{}»: {}", text_of(&r.response["oldUri"]), r.message())));
        }
        r.done("The redirect").map(|_| ())
    }

    pub async fn redirect_remove(&self, id: &str) -> Result<()> {
        let r = self.widget(&format!("{WIDGET}/delete/"), &[("id", id)], true).await?;
        self.memo.forget(FACT);
        r.done("The redirect was not deleted").map(|_| ())
    }

    /// The generator of the panel. It answers OK whatever it did.
    pub async fn redirect_generate(&self, sections: &[String], kind: &str) -> Result<Ajax> {
        let mut f: Vec<(&str, &str)> = sections.iter().map(|s| ("handlers[]", s.as_str())).collect();
        f.push(("type", kind));
        let r = self.widget("/_widget/p_url_history_generator/generate/", &f, false).await?;
        self.memo.forget(FACT);
        r.done("The generator of redirects")
    }
}

#[cfg(test)]
mod tests {
    use super::super::grid;
    use super::*;

    const ROW: &str = r#"<table><tr id='dataGridRow_2' class='draggable '><td class='' ><div id="u1" data-handler="4" data-record="97">
        <ul><li class="p-url-history-item"><input type="text" class="field j-input" data-id="2" value="/katalog"><p>/katalog</p></li>
        <li class="p-url-history-item"><input type="text" class="field j-input" data-id="7" value="/old?id=5&amp;a=1"></li></ul></div>
        <script>var t = '<li class="p-url-history-item"><input class="field j-input" data-id="0" value=""></li>';</script></td>
        <td><input type='hidden' name='names[1][id]' value='2'>/katalog</td><td>/</td><td>Структура сайту</td><td class=' number'>Каталог</td></tr></table>"#;

    #[test]
    fn a_row_gives_the_address_and_the_old_ones() {
        let a = address(&grid::rows(ROW)[0]).unwrap();
        assert_eq!((a.handler.as_str(), a.record.as_str(), a.url.as_str(), a.title.as_str()), ("4", "97", "/katalog/", "Каталог"));
        assert_eq!(a.old.iter().map(|o| (o.id.as_str(), o.from.as_str())).collect::<Vec<_>>(), [("2", "/katalog"), ("7", "/old?id=5&a=1")]);
        assert_eq!(unpack(&pack(std::slice::from_ref(&a))), [a]);
    }

    #[test]
    fn an_address_becomes_a_path_of_the_store() {
        let b = "https://shop.ua";
        assert_eq!(as_path(b, "https://shop.ua/a/b/").unwrap(), "/a/b/");
        assert_eq!(as_path(b, "http://shop.ua").unwrap(), "/");
        assert_eq!(as_path(b, "old").unwrap(), "/old");
        assert_eq!(as_path(b, "/%D1%81%D1%82?x=%20#top").unwrap(), "/ст?x=%20");
        assert!(as_path(b, "https://other.ua/a").is_err() && as_path(b, "https://shop.ua.evil/a").is_err() && as_path(b, " ").is_err());
        assert_eq!(loose("/Katalog/?a=B"), "/katalog?a=B");
    }
}
