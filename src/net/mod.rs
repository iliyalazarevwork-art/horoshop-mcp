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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Stores sit behind a bot filter. Without a full browser string the admin login
/// answers HTTP 200 and «not logged in», which looks like a wrong password.
pub const BROWSER_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/147.0.0.0 Safari/537.36";
const CLIENT_HINT: &str = "\"Chromium\";v=\"147\", \"Google Chrome\";v=\"147\", \"Not.A/Brand\";v=\"99\"";
const MAX_REDIRECTS: usize = 6;
const CONNECT_RETRIES: u64 = 2;
/// The store limits the requests of one address, about a hundred in half a minute. It asks to
/// wait for a minute, but lets requests in after some seconds. So one request waits step by step.
const BUSY_WAITS: [u64; 6] = [1, 2, 4, 8, 15, 15];
/// A store that asks for more seconds than this has another limit, and these waits do not help.
const USUAL_WAIT: u64 = 90;

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    base: Arc<str>,
    /// The store is busy until then. All requests to it wait, not only the one that heard it.
    busy_until: Arc<Mutex<Option<Instant>>>,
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
            headers: vec![("content-type", "application/json".into()), ("accept", "application/json".into()), ("x-requested-with", "XMLHttpRequest".into())],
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
        Self { client, base: base.trim_end_matches('/').into(), busy_until: Arc::default() }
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
                let value =
                    HeaderValue::from_str(value).map_err(|_| Error::new(Kind::BadArgs, format!("Header {name} has a character that HTTP does not allow")))?;
                headers.insert(HeaderName::from_static(name), value);
            }
            if own_host
                && let Some(line) = jar.as_ref().and_then(|j| j.header())
                && let Ok(value) = HeaderValue::from_str(&line)
            {
                headers.insert("cookie", value);
            }
            let res = self.attempt(&method, &url, headers, body.as_deref()).await.map_err(|e| self.network(&req.path, &e))?;
            if is_busy(&res) {
                return Err(self.too_many(&req.path, res.headers()));
            }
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

    /// Repeats only when the store did nothing: there was no connection, or its front door
    /// said «too many requests». So a second attempt cannot double a write.
    async fn attempt(&self, method: &Method, url: &str, headers: HeaderMap, body: Option<&[u8]>) -> reqwest::Result<reqwest::Response> {
        let mut tries = 0;
        let mut waits = BUSY_WAITS.into_iter();
        loop {
            self.calm().await;
            let mut out = self.client.request(method.clone(), url).headers(headers.clone());
            if let Some(b) = body {
                out = out.body(b.to_vec());
            }
            match out.send().await {
                Err(e) if e.is_connect() && tries < CONNECT_RETRIES => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(250 * tries)).await;
                }
                Ok(r) if is_busy(&r) => {
                    let asked = asked_wait(r.headers()).unwrap_or(USUAL_WAIT);
                    match waits.next() {
                        Some(wait) if asked <= USUAL_WAIT => self.busy_for(Duration::from_secs(wait.min(asked))),
                        _ => return Ok(r),
                    }
                }
                other => return other,
            }
        }
    }

    fn busy_for(&self, wait: Duration) {
        let until = Instant::now() + wait;
        let mut now = self.busy_until.lock().unwrap_or_else(|e| e.into_inner());
        *now = Some(now.map_or(until, |t| t.max(until)));
    }

    /// Waits while the store is busy. Another request can make this time longer.
    async fn calm(&self) {
        loop {
            let until = *self.busy_until.lock().unwrap_or_else(|e| e.into_inner());
            match until.map(|t| t.saturating_duration_since(Instant::now())) {
                Some(rest) if !rest.is_zero() => tokio::time::sleep(rest).await,
                _ => return,
            }
        }
    }

    fn too_many(&self, path: &str, headers: &HeaderMap) -> Error {
        let short = path.split('?').next().unwrap_or(path);
        let wait = asked_wait(headers).map_or("a minute".into(), |s| format!("{s} seconds"));
        Error::new(Kind::RateLimited, format!("{} {short}: the store gets too many requests now, so it did not do this one", self.host()))
            .hint(format!("Wait {wait} and repeat the same call. If it happens often, set HOROSHOP_PARALLEL=3"))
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

/// «Too many requests» from the front door of the store. The public API says the same about
/// its limit per hour, but in JSON: a short wait does not help there.
fn is_busy(r: &reqwest::Response) -> bool {
    let is_json = r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("json"));
    r.status().as_u16() == 429 && !is_json
}

/// How many seconds the store asks to wait.
fn asked_wait(headers: &HeaderMap) -> Option<u64> {
    headers.get("retry-after")?.to_str().ok()?.trim().parse().ok()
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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn location_is_resolved_like_a_browser_does() {
        let from = "https://shop.ua/adminLegacy/save.php?x=1";
        assert_eq!(resolve(from, "/edit"), "https://shop.ua/edit");
        assert_eq!(resolve(from, "data.php?handler=4"), "https://shop.ua/adminLegacy/data.php?handler=4");
        assert_eq!(resolve(from, "https://cdn.ua/a"), "https://cdn.ua/a");
        assert_eq!(resolve(from, "//cdn.ua/a"), "https://cdn.ua/a");
        assert_eq!(resolve("https://shop.ua", "/a"), "https://shop.ua/a");
    }

    /// A store that gives these answers in turn, one for each connection. It counts them.
    async fn store(answers: Vec<&'static str>) -> (Http, Arc<Mutex<Vec<String>>>) {
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = Http::new(client(Duration::from_secs(5)).unwrap(), &format!("http://{}", door.local_addr().unwrap()));
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = seen.clone();
        tokio::spawn(async move {
            for a in answers {
                let (mut s, _) = door.accept().await.unwrap();
                let mut buf = vec![0; 4096];
                let n = s.read(&mut buf).await.unwrap();
                log.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string());
                s.write_all(format!("HTTP/1.1 {a}").as_bytes()).await.unwrap();
            }
        });
        (http, seen)
    }

    const BUSY: &str = "429 Too Many Requests\r\ncontent-type: text/html\r\nretry-after: 0\r\nconnection: close\r\ncontent-length: 0\r\n\r\n";
    const FINE: &str = "200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\nok";

    #[tokio::test]
    async fn a_busy_store_gets_the_same_request_again() {
        let (http, seen) = store(vec![BUSY, BUSY, FINE]).await;
        let r = http.send(&Req::post_json("/save", &serde_json::json!({ "a": 1 })), None).await.unwrap();
        assert_eq!((r.status, r.text().as_ref()), (200, "ok"));
        assert_eq!(*seen.lock().unwrap(), ["POST /save HTTP/1.1"; 3]);
    }

    #[tokio::test]
    async fn a_store_that_stays_busy_is_an_error_that_a_model_can_repeat() {
        let long = "429 Too Many Requests\r\ncontent-type: text/html\r\nretry-after: 900\r\nconnection: close\r\ncontent-length: 0\r\n\r\n";
        for (answers, asked) in [(vec![long], 1), (vec![BUSY; 7], 7)] {
            let (http, seen) = store(answers).await;
            let e = http.send(&Req::get("/orders?page=2"), None).await.unwrap_err();
            assert!(e.kind == Kind::RateLimited && e.kind.retry() && e.message.contains("/orders:"), "{e}");
            assert_eq!(seen.lock().unwrap().len(), asked);
        }
    }

    #[tokio::test]
    async fn the_limit_per_hour_of_the_api_is_told_at_once() {
        let (http, seen) = store(vec!["429 Too Many Requests\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{}"]).await;
        let r = http.send(&Req::get("/api/orders/get/"), None).await.unwrap();
        assert_eq!((r.status, seen.lock().unwrap().len()), (429, 1));
    }

    #[tokio::test]
    async fn one_busy_answer_stops_all_requests() {
        let (http, _) = store(vec![FINE]).await;
        http.busy_for(Duration::from_millis(150));
        http.busy_for(Duration::from_millis(1));
        let start = Instant::now();
        http.clone().send(&Req::get("/"), None).await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(150), "a shorter wait does not end a longer one");
    }

    #[test]
    fn cookies_never_leave_the_store() {
        let h = Http::new(reqwest::Client::new(), "https://shop.ua/");
        assert!(h.is_own("https://shop.ua/a"));
        assert!(!h.is_own("https://shop.ua.evil.com/a"));
        assert!(!h.is_own("https://api.other.com/"));
    }
}
