//! HTTP for one store: one pooled HTTP/2 client, manual redirects, cookies by hand.

pub mod body;
pub mod cookies;

pub use body::{File, Multipart, form_encode};
pub use cookies::Jar;

use crate::error::{Error, Kind, Result};
use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

/// Stores sit behind a bot filter. Without a full browser string the admin login
/// answers HTTP 200 and «not logged in», which looks like a wrong password.
pub const BROWSER_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/147.0.0.0 Safari/537.36";
const CLIENT_HINT: &str = "\"Chromium\";v=\"147\", \"Google Chrome\";v=\"147\", \"Not.A/Brand\";v=\"99\"";
const MAX_REDIRECTS: usize = 6;
const CONNECT_RETRIES: u64 = 2;

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    base: Arc<str>,
}

pub struct Req {
    pub method: Method,
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
    /// Follow redirects. The save endpoints answer 302, and that 302 is the signal.
    pub follow: bool,
}

impl Req {
    pub fn get(path: impl Into<String>) -> Self {
        Self { method: Method::GET, path: path.into(), headers: vec![("accept", "text/html,*/*".into())], body: None, follow: true }
    }

    pub fn get_json(path: impl Into<String>) -> Self {
        let mut r = Self::get(path);
        r.headers = vec![("accept", "application/json".into()), ("x-requested-with", "XMLHttpRequest".into())];
        r.follow = false;
        r
    }

    /// A JSON body with any method.
    pub fn json(method: Method, path: impl Into<String>, body: &Value) -> Self {
        Self {
            method,
            path: path.into(),
            headers: vec![
                ("content-type", "application/json".into()),
                ("accept", "application/json".into()),
                ("x-requested-with", "XMLHttpRequest".into()),
            ],
            body: Some(body.to_string().into_bytes()),
            follow: false,
        }
    }

    pub fn post_json(path: impl Into<String>, body: &Value) -> Self {
        Self::json(Method::POST, path, body)
    }

    /// `application/x-www-form-urlencoded`. A repeated name stays repeated.
    pub fn post_form<K: AsRef<str>, V: AsRef<str>>(path: impl Into<String>, fields: &[(K, V)]) -> Self {
        Self {
            method: Method::POST,
            path: path.into(),
            headers: vec![
                ("content-type", "application/x-www-form-urlencoded".into()),
                ("accept", "application/json, text/html, */*".into()),
                ("x-requested-with", "XMLHttpRequest".into()),
            ],
            body: Some(form_encode(fields).into_bytes()),
            follow: false,
        }
    }

    pub fn post_multipart(path: impl Into<String>, parts: Multipart) -> Self {
        let (content_type, body) = parts.finish();
        Self {
            method: Method::POST,
            path: path.into(),
            headers: vec![("content-type", content_type), ("accept", "text/html, application/json, */*".into())],
            body: Some(body),
            follow: false,
        }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.into()));
        self
    }

    pub fn follow(mut self, yes: bool) -> Self {
        self.follow = yes;
        self
    }

    /// True when a repeat cannot double a change in the store.
    pub fn is_safe(&self) -> bool {
        self.method == Method::GET || self.method == Method::HEAD
    }
}

#[derive(Debug, Clone)]
pub struct Resp {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.body)
    }

    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    pub fn location(&self) -> Option<&str> {
        self.header("location")
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The first characters of the answer for an error message, on one line.
    pub fn snippet(&self) -> String {
        let t = self.text();
        let flat: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
        flat.chars().take(160).collect()
    }
}

pub fn client(timeout: Duration) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(BROWSER_UA)
        .redirect(reqwest::redirect::Policy::none())
        .tcp_nodelay(true)
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(90))
        .http2_adaptive_window(true)
        .http2_keep_alive_interval(Duration::from_secs(20))
        .http2_keep_alive_while_idle(true)
        .build()
        .map_err(|e| Error::new(Kind::Internal, format!("HTTP client: {e}")))
}

impl Http {
    pub fn new(client: reqwest::Client, base: &str) -> Self {
        Self { client, base: base.trim_end_matches('/').into() }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn host(&self) -> &str {
        self.base.split("://").nth(1).unwrap_or(&self.base)
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else if path.starts_with('/') {
            format!("{}{path}", self.base)
        } else {
            format!("{}/{path}", self.base)
        }
    }

    /// Sends one request. The cookies of `jar` go only to the host of the store.
    pub async fn send(&self, req: &Req, mut jar: Option<&mut Jar>) -> Result<Resp> {
        let mut url = self.url(&req.path);
        let mut method = req.method.clone();
        let mut body = req.body.clone();
        for _ in 0..=MAX_REDIRECTS {
            let own_host = self.is_own(&url);
            let mut headers = HeaderMap::with_capacity(req.headers.len() + 4);
            headers.insert("sec-ch-ua", HeaderValue::from_static(CLIENT_HINT));
            headers.insert("accept-language", HeaderValue::from_static("uk-UA,uk;q=0.9,ru;q=0.8,en;q=0.7"));
            for (name, value) in &req.headers {
                if body.is_none() && *name == "content-type" {
                    continue;
                }
                let value = HeaderValue::from_str(value).map_err(|_| Error::new(Kind::BadArgs, format!("Header {name} has a character that HTTP does not allow")))?;
                headers.insert(HeaderName::from_static(name), value);
            }
            if own_host
                && let Some(line) = jar.as_ref().and_then(|j| j.header())
                && let Ok(value) = HeaderValue::from_str(&line)
            {
                headers.insert("cookie", value);
            }
            let res = self.attempt(&method, &url, headers, body.as_deref()).await.map_err(|e| self.network(&req.path, &e))?;
            let status = res.status().as_u16();
            let headers = res.headers().clone();
            if own_host && let Some(j) = jar.as_mut() {
                j.absorb(&headers);
            }
            let bytes = res.bytes().await.map_err(|e| self.network(&req.path, &e))?;
            let resp = Resp { status, headers, body: bytes.into() };
            let target = resp.location().map(str::to_string);
            match target {
                Some(to) if req.follow && (300..400).contains(&status) => {
                    url = resolve(&url, &to);
                    if status != 307 && status != 308 {
                        method = Method::GET;
                        body = None;
                    }
                }
                _ => return Ok(resp),
            }
        }
        Err(Error::new(Kind::UnexpectedPage, format!("{} redirects more than {MAX_REDIRECTS} times", req.path)))
    }

    /// Repeats only when there was no connection: then the store saw nothing, and a
    /// second attempt cannot double a write.
    async fn attempt(&self, method: &Method, url: &str, headers: HeaderMap, body: Option<&[u8]>) -> reqwest::Result<reqwest::Response> {
        let mut tries = 0;
        loop {
            let mut out = self.client.request(method.clone(), url).headers(headers.clone());
            if let Some(b) = body {
                out = out.body(b.to_vec());
            }
            match out.send().await {
                Err(e) if e.is_connect() && tries < CONNECT_RETRIES => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(250 * tries)).await;
                }
                other => return other,
            }
        }
    }

    fn is_own(&self, url: &str) -> bool {
        url.strip_prefix(&*self.base).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
    }

    fn network(&self, path: &str, e: &reqwest::Error) -> Error {
        let short = path.split('?').next().unwrap_or(path);
        let what = if e.is_timeout() {
            "no answer in time".to_string()
        } else if e.is_connect() {
            "cannot connect".to_string()
        } else {
            // The deepest source names the real cause. The outer text repeats the URL.
            let mut cause: &dyn std::error::Error = e;
            while let Some(next) = cause.source() {
                cause = next;
            }
            cause.to_string()
        };
        Error::new(Kind::Network, format!("{} {short}: {what}", self.host()))
    }
}

/// Resolves a `Location` header against the address that sent it.
fn resolve(from: &str, to: &str) -> String {
    if to.starts_with("http://") || to.starts_with("https://") {
        return to.to_string();
    }
    let scheme_end = from.find("://").map_or(0, |i| i + 3);
    let host_end = from[scheme_end..].find('/').map_or(from.len(), |i| scheme_end + i);
    if let Some(rest) = to.strip_prefix("//") {
        return format!("{}{rest}", &from[..scheme_end]);
    }
    if to.starts_with('/') {
        return format!("{}{to}", &from[..host_end]);
    }
    let path = from.split(['?', '#']).next().unwrap_or(from);
    let dir = path.rfind('/').filter(|i| *i >= host_end).map_or(path, |i| &path[..i]);
    format!("{dir}/{to}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_is_resolved_like_a_browser_does() {
        let from = "https://shop.ua/adminLegacy/save.php?x=1";
        assert_eq!(resolve(from, "/edit"), "https://shop.ua/edit");
        assert_eq!(resolve(from, "data.php?handler=4"), "https://shop.ua/adminLegacy/data.php?handler=4");
        assert_eq!(resolve(from, "https://cdn.ua/a"), "https://cdn.ua/a");
        assert_eq!(resolve(from, "//cdn.ua/a"), "https://cdn.ua/a");
        assert_eq!(resolve("https://shop.ua", "/a"), "https://shop.ua/a");
    }

    #[test]
    fn cookies_never_leave_the_store() {
        let h = Http::new(reqwest::Client::new(), "https://shop.ua/");
        assert!(h.is_own("https://shop.ua/a"));
        assert!(!h.is_own("https://shop.ua.evil.com/a"));
        assert!(!h.is_own("https://api.other.com/"));
    }
}
