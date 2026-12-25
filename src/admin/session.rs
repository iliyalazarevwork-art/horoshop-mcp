//! The session of the admin panel.
//!
//! One session answers many requests at the same time: the panel does not lock it.
//! Only the view of a list (its filter and its page size) lives in the session, so
//! a walk over one list holds a lock for this list.
//!
//! Each process has its own session file. Two processes on one computer then never
//! change the filter of each other, and a new process starts without a login.

use crate::config::{Options, StoreConf, write_private};
use crate::error::{Error, Kind, Result, rejected, unexpected};
use crate::html;
use crate::memo::Memo;
use crate::net::{Http, Jar, Req, Resp};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// The panel guards its writes with this constant. The real protection is the session.
pub const CHECKCODE: &str = "yamete_kudasai";
const SESSION_COOKIE: &str = "API_SESSION_ID";
/// After this time an answer without a clear «no session» sign needs a check first.
const TRUST: Duration = Duration::from_secs(300);
const MAX_SLOTS: usize = 64;
const NETWORK_RETRIES: u32 = 2;

#[derive(Default)]
struct Session {
    jar: Jar,
    csrf: Option<String>,
    /// The last moment when the panel showed that the session is valid.
    seen: Option<Instant>,
    /// The PHP part of the panel knows the session only after one PHP page.
    warm: bool,
    /// Grows with every login. A request with an old number does not log in again.
    age: u64,
}

struct Slot {
    file: PathBuf,
    /// The lock lives as long as this process.
    _lock: File,
}

pub struct Admin {
    pub http: Http,
    conf: StoreConf,
    pub opts: Arc<Options>,
    pub memo: Arc<Memo>,
    session: Mutex<Session>,
    slot: Option<Slot>,
    login: tokio::sync::Mutex<()>,
    gate: Semaphore,
    lists: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Which filters the session has in each list, from the last answer.
    filters: Mutex<HashMap<u32, Vec<String>>>,
}

/// The answer of an endpoint that speaks JSON: `{status, response}`.
#[derive(Debug, Clone)]
pub struct Ajax {
    pub http: u16,
    pub status: String,
    pub response: Value,
    pub body: Value,
    pub text: String,
}

impl Ajax {
    pub fn ok(&self) -> bool {
        matches!(self.status.as_str(), "OK" | "200" | "SUCCESS")
    }

    /// The words that the panel shows to a person.
    pub fn message(&self) -> String {
        for v in [
            &self.response["message"],
            &self.response["error_message"],
            &self.body["message"],
            &self.body["errorsList"],
            &self.response["errors"],
            &self.response,
        ] {
            match v {
                Value::String(s) if !s.is_empty() => return html::text(s),
                Value::Array(a) if !a.is_empty() => return Value::Array(a.clone()).to_string(),
                Value::Object(o) if !o.is_empty() => return v.to_string().chars().take(300).collect(),
                _ => {}
            }
        }
        format!("HTTP {} {}", self.http, self.text.chars().take(160).collect::<String>())
    }

    /// Gives the answer when it is OK, an error in words when it is not.
    pub fn done(self, what: &str) -> Result<Ajax> {
        if self.ok() { Ok(self) } else { Err(rejected(format!("{what}: {} {}", self.status, self.message()))) }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the first session file that no other process uses.
fn take_slot(dir: &Path) -> Option<Slot> {
    fs::create_dir_all(dir).ok()?;
    (0..MAX_SLOTS).find_map(|n| {
        // Windows refuses to lock a file that is open only for append.
        let lock = File::options().create(true).read(true).append(true).open(dir.join(format!("session-{n}.lock"))).ok()?;
        lock.try_lock().ok()?;
        Some(Slot { file: dir.join(format!("session-{n}.json")), _lock: lock })
    })
}

/// Endpoints that answer an unknown session with «400» or «404» instead of «log in».
fn hides_expiry(path: &str) -> bool {
    !(path.starts_with("/adminLegacy/") || path.starts_with("/core-api/") || path.starts_with("/reports/"))
}

fn expired(path: &str, r: &Resp) -> bool {
    match r.status {
        401 => true,
        403 => path.starts_with("/core-api/"),
        200 => r.body.len() < 400 && (r.text().contains("\"UNAUTHORIZED\"") || r.text().contains("AUTHORIZATION_ERROR")),
        _ => false,
    }
}

impl Admin {
    pub fn new(http: Http, conf: StoreConf, opts: Arc<Options>, memo: Arc<Memo>, dir: &Path) -> Self {
        let slot = take_slot(dir);
        let mut session = Session::default();
        if let Some(v) = slot.as_ref().and_then(|s| fs::read(&s.file).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            && v["login"].as_str() == Some(&conf.login)
        {
            session.jar = Jar::from_json(&v["cookies"]);
        }
        let gate = Semaphore::new(opts.parallel);
        Self {
            http,
            conf,
            opts,
            memo,
            session: Mutex::new(session),
            slot,
            login: tokio::sync::Mutex::new(()),
            gate,
            lists: Mutex::default(),
            filters: Mutex::default(),
        }
    }

    /// The lock of one list. Hold it while the filter or the page size matters.
    pub async fn list_lock(&self, key: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let one = lock(&self.lists).entry(key.to_string()).or_default().clone();
        one.lock_owned().await
    }

    /// None: this process did not see the list yet.
    pub fn active_filters(&self, handler: u32) -> Option<Vec<String>> {
        lock(&self.filters).get(&handler).cloned()
    }

    pub fn set_active_filters(&self, handler: u32, columns: Vec<String>) {
        lock(&self.filters).insert(handler, columns);
    }

    fn save(&self) {
        let mut s = lock(&self.session);
        if !s.jar.dirty {
            return;
        }
        s.jar.dirty = false;
        if let Some(slot) = &self.slot {
            let v = json!({ "login": self.conf.login, "cookies": s.jar.to_json() });
            let _ = write_private(&slot.file, v.to_string().as_bytes());
        }
    }

    /// Logs in when the session is not newer than `age`.
    pub async fn log_in(&self, age: Option<u64>) -> Result<()> {
        let _one = self.login.lock().await;
        if let Some(age) = age
            && lock(&self.session).age > age
        {
            return Ok(());
        }
        if self.conf.login.is_empty() || self.conf.password.is_empty() {
            return Err(Error::new(Kind::Config, format!("Store «{}» has no login or no password, so the admin panel is not available", self.conf.name))
                .hint(self.conf.fix()));
        }
        let mut jar = Jar::default();
        let body = json!({ "login": self.conf.login, "password": self.conf.password });
        let res = self.http.send(&Req::post_json("/core-api/admin/security/login", &body), Some(&mut jar)).await?;
        if jar.get(SESSION_COOKIE).is_none() {
            let why = res.json().map(|v| v["errorsList"].to_string()).filter(|s| s != "null").unwrap_or_else(|| format!("HTTP {}", res.status));
            return Err(Error::new(Kind::Auth, format!("The admin panel of {} did not accept the login: {why}", self.http.host()))
                .hint(format!("Check the login and the password. {}", self.conf.fix())));
        }
        {
            let mut s = lock(&self.session);
            let age = s.age + 1;
            jar.dirty = true;
            *s = Session { jar, csrf: None, seen: Some(Instant::now()), warm: false, age };
        }
        lock(&self.filters).clear();
        self.save();
        Ok(())
    }

    /// Sends one request with the session. Logs in again when the session is over.
    pub async fn send(&self, req: Req) -> Result<Resp> {
        let empty = lock(&self.session).jar.is_empty();
        if empty {
            self.log_in(Some(0)).await?;
        } else if hides_expiry(&req.path) && !lock(&self.session).seen.is_some_and(|t| t.elapsed() < TRUST) {
            self.verify().await?;
        }
        let (res, age) = self.once(&req).await?;
        if !expired(&req.path, &res) {
            return Ok(res);
        }
        // «No session» means that the panel did nothing, so a write can go again.
        self.log_in(Some(age)).await?;
        let (res, _) = self.once(&req).await?;
        if expired(&req.path, &res) {
            return Err(Error::new(Kind::Auth, format!("The admin panel does not give access to {}", req.path.split('?').next().unwrap_or("")))
                .hint("The role of this user has no right for this section"));
        }
        Ok(res)
    }

    async fn verify(&self) -> Result<()> {
        let (r, age) = self.once(&Req::get_json("/core-api/admin/security/logged_status")).await?;
        let logged = r.json().is_some_and(|v| v["payload"]["user"]["logged"] == json!(true));
        if logged { Ok(()) } else { self.log_in(Some(age)).await }
    }

    async fn once(&self, req: &Req) -> Result<(Resp, u64)> {
        let _permit = self.gate.acquire().await.map_err(|_| Error::new(Kind::Internal, "The request gate is closed"))?;
        let mut tries = 0;
        loop {
            let (mut jar, age) = {
                let s = lock(&self.session);
                (s.jar.clone(), s.age)
            };
            jar.dirty = false;
            match self.http.send(req, Some(&mut jar)).await {
                Ok(res) => {
                    let mut s = lock(&self.session);
                    if s.age == age {
                        if jar.dirty {
                            s.jar = jar;
                        }
                        if !expired(&req.path, &res) && !hides_expiry(&req.path) {
                            s.seen = Some(Instant::now());
                            s.warm |= req.path.starts_with("/adminLegacy/");
                        }
                    }
                    drop(s);
                    self.save();
                    return Ok((res, age));
                }
                // A GET can go again. A write can be done already, so it goes one time.
                Err(e) if e.kind == Kind::Network && req.is_safe() && tries < NETWORK_RETRIES => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(300 * u64::from(tries))).await;
                }
                Err(e) if e.kind == Kind::Network && !req.is_safe() => {
                    return Err(Error::new(Kind::Network, format!("{}. The store can have the change already", e.message))
                        .hint("Read the record before you repeat the write"));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// A page of the panel as text.
    pub async fn page(&self, path: impl Into<String>) -> Result<String> {
        let path = path.into();
        let short = path.split("&checkcode").next().unwrap_or(&path).to_string();
        let r = self.send(Req::get(path)).await?;
        match r.status {
            200..=299 => Ok(r.text().into_owned()),
            404 | 503 => Err(Error::new(Kind::NotFound, format!("The panel has no page {short} (HTTP {})", r.status))
                .hint("The record with this id does not exist, or this store does not have the section")),
            s => Err(unexpected(format!("{short}: HTTP {s}"))),
        }
    }

    pub async fn get_json(&self, path: impl Into<String>) -> Result<Ajax> {
        self.ajax(Req::get_json(path)).await
    }

    pub async fn post_json(&self, path: impl Into<String>, body: &Value) -> Result<Ajax> {
        self.ajax(Req::post_json(path, body)).await
    }

    pub async fn post_form<K: AsRef<str>, V: AsRef<str>>(&self, path: impl Into<String>, fields: &[(K, V)]) -> Result<Ajax> {
        self.ajax(Req::post_form(path, fields)).await
    }

    /// Reads the answer of any endpoint that speaks JSON. The old scripts add
    /// JavaScript after the object, so only the first value counts.
    pub async fn ajax(&self, req: Req) -> Result<Ajax> {
        let r = self.send(req).await?;
        let text = r.text().into_owned();
        let body = serde_json::Deserializer::from_str(&text).into_iter::<Value>().next().and_then(|v| v.ok()).unwrap_or(Value::Null);
        let status = match &body["status"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        // `/core-api/` calls its answer «payload», the other parts call it «response».
        let response = [&body["response"], &body["payload"]].into_iter().find(|v| !v.is_null()).cloned().unwrap_or(Value::Null);
        Ok(Ajax { http: r.status, status, response, body, text })
    }

    /// Calls `/core-api/…` and gives the payload.
    pub async fn core(&self, req: Req) -> Result<Value> {
        let what = req.path.split('?').next().unwrap_or("").trim_start_matches("/core-api/admin/").to_string();
        Ok(self.ajax(req).await?.done(&what)?.response)
    }

    /// The price import and the marketplaces need a session that the PHP part knows.
    pub async fn warm_up(&self) -> Result<()> {
        if !lock(&self.session).warm {
            self.send(Req::get("/adminLegacy/index.php").follow(false)).await?;
        }
        Ok(())
    }

    /// The token for the endpoints that check `X-CSRF-Token`.
    pub async fn csrf(&self) -> Result<String> {
        if let Some(t) = lock(&self.session).csrf.clone() {
            return Ok(t);
        }
        let page = self.page(format!("/adminLegacy/utils/edit-client-styles.php?checkcode={CHECKCODE}")).await?;
        let token = html::js_string(&page, "GLOBAL_CSRF_TOKEN").ok_or_else(|| unexpected("The panel page has no CSRF token"))?.to_string();
        lock(&self.session).csrf = Some(token.clone());
        Ok(token)
    }

    pub fn forget_csrf(&self) {
        lock(&self.session).csrf = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderMap;

    fn resp(status: u16, body: &str) -> Resp {
        Resp { status, headers: HeaderMap::new(), body: body.into() }
    }

    #[test]
    fn every_form_of_a_lost_session_is_seen() {
        assert!(expired("/adminLegacy/data.php?handler=17", &resp(401, "")));
        assert!(expired("/core-api/admin/banners", &resp(403, r#"{"status":1001}"#)));
        assert!(expired("/adminLegacy/js/lookup.php", &resp(200, r#"{"status":"UNAUTHORIZED","response":[]}status = 'UNAUTHORIZED'"#)));
        assert!(expired("/api/dashboard/getData", &resp(200, r#"{"status":"AUTHORIZATION_ERROR"}"#)));
        assert!(!expired("/adminLegacy/edit.php", &resp(503, "")));
        assert!(!expired("/order/submit/", &resp(200, r#"{"status":"OK"}"#)));
        assert!(hides_expiry("/languages/save/") && !hides_expiry("/adminLegacy/save.php"));
    }

    #[test]
    fn two_processes_never_share_a_session_file() {
        let dir = std::env::temp_dir().join(format!("horoshop-mcp-slot-{}", std::process::id()));
        let a = take_slot(&dir).unwrap();
        let b = take_slot(&dir).unwrap();
        assert_ne!(a.file, b.file);
        let first = a.file.clone();
        drop(a);
        assert_eq!(take_slot(&dir).unwrap().file, first);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn messages_of_the_panel_become_words() {
        let a = Ajax {
            http: 200, status: "ERROR".into(), response: json!({"message":"<b>Ціна</b>&nbsp;порожня"}), body: Value::Null, text: String::new()
        };
        assert_eq!(a.message(), "Ціна порожня");
        assert!(a.done("Save").unwrap_err().message.contains("Ціна порожня"));
    }
}
