//! The public API of a store: `POST /api/<function>/` with a token.
//!
//! A token lives 600 seconds. It is kept on the disk, so a new process starts
//! without a login. Several calls at the same time wait for one login.

use crate::config::{StoreConf, write_private};
use crate::error::{Error, Kind, Result, rejected};
use crate::net::{Http, Req};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const TOKEN_LIFE: u64 = 600;
/// A token that ends in a moment is already too old for a long export.
const TOKEN_MARGIN: u64 = 45;

pub struct Api {
    http: Http,
    conf: StoreConf,
    file: PathBuf,
    token: Mutex<Option<(String, u64)>>,
    login: tokio::sync::Mutex<()>,
}

/// The answer of the store: `status` is OK, EMPTY or WARNING here, never an error.
#[derive(Debug, Clone)]
pub struct ApiOut {
    pub status: String,
    pub response: Value,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Api {
    pub fn new(http: Http, conf: StoreConf, dir: &std::path::Path) -> Self {
        let file = dir.join("token.json");
        let saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| {
            // Another login on the same store has other rights.
            (v["login"].as_str() == Some(&conf.login)).then_some(())?;
            Some((v["token"].as_str()?.to_string(), v["exp"].as_u64()?))
        });
        Self { http, conf, file, token: Mutex::new(saved), login: tokio::sync::Mutex::new(()) }
    }

    fn cached(&self) -> Option<String> {
        let t = self.token.lock().unwrap_or_else(|e| e.into_inner());
        t.as_ref().filter(|(_, exp)| *exp > now() + TOKEN_MARGIN).map(|(t, _)| t.clone())
    }

    /// Returns a token that is not `bad`.
    async fn token(&self, bad: Option<&str>) -> Result<String> {
        if let Some(t) = &self.conf.token {
            return Ok(t.clone());
        }
        let good = |t: &String| Some(t.as_str()) != bad;
        if let Some(t) = self.cached().filter(good) {
            return Ok(t);
        }
        let _one = self.login.lock().await;
        if let Some(t) = self.cached().filter(good) {
            return Ok(t);
        }
        if self.conf.login.is_empty() || self.conf.password.is_empty() {
            return Err(Error::new(Kind::Config, format!("Store «{}» has no login or no password", self.conf.name)).hint("Run: horoshop-mcp login"));
        }
        let body = json!({ "login": self.conf.login, "password": self.conf.password });
        let out = self.post("auth", &body).await.map_err(|e| {
            if e.kind == Kind::Rejected {
                Error::new(Kind::Auth, format!("The API of {} did not accept the login: {}", self.http.host(), e.message))
                    .hint("The API needs the «Логін» of the user, not the e-mail. The admin panel accepts both")
            } else {
                e
            }
        })?;
        let token = out.response["token"].as_str().ok_or_else(|| Error::new(Kind::Auth, "The answer to auth has no token"))?.to_string();
        let exp = now() + TOKEN_LIFE;
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = Some((token.clone(), exp));
        let saved = json!({ "login": self.conf.login, "token": token, "exp": exp });
        // A cache that cannot be written makes the next start slower, nothing else.
        let _ = write_private(&self.file, saved.to_string().as_bytes());
        Ok(token)
    }

    /// Forces a new login. Used by the check of the credentials.
    pub async fn check(&self) -> Result<()> {
        let old = self.cached();
        self.token(old.as_deref()).await.map(|_| ())
    }

    /// Calls one function. `params` is an object without a token.
    pub async fn call(&self, func: &str, params: Value) -> Result<ApiOut> {
        let mut body = match params {
            Value::Object(m) => m,
            Value::Null => Map::new(),
            _ => return Err(Error::new(Kind::BadArgs, "The parameters of an API function are an object")),
        };
        let token = self.token(None).await?;
        body.insert("token".into(), json!(token));
        match self.post(func, &Value::Object(body.clone())).await {
            Err(e) if e.kind == Kind::Auth && self.conf.token.is_none() => {
                body.insert("token".into(), json!(self.token(Some(&token)).await?));
                self.post(func, &Value::Object(body)).await
            }
            other => other,
        }
    }

    async fn post(&self, func: &str, body: &Value) -> Result<ApiOut> {
        let req = Req::post_json(format!("/api/{}/", func.trim_matches('/')), body);
        let res = self.http.send(&req, None).await?;
        let Some(v) = res.json() else {
            return Err(Error::new(Kind::UnexpectedPage, format!("{func}: HTTP {}, the answer is not JSON: {}", res.status, res.snippet())));
        };
        read(func, &v)
    }
}

/// Turns the answer into a result. Every status that is not OK, EMPTY or WARNING is an error.
fn read(func: &str, v: &Value) -> Result<ApiOut> {
    let status = v["status"].as_str().unwrap_or("").to_string();
    let response = v.get("response").cloned().unwrap_or(Value::Null);
    if matches!(status.as_str(), "OK" | "EMPTY" | "WARNING") {
        return Ok(ApiOut { status, response });
    }
    let message = response["message"].as_str().or_else(|| response.as_str()).unwrap_or("no message").to_string();
    let code = response["code"].as_i64().unwrap_or(0);
    let text = format!("{func}: {status} {message}");
    // `hooks/unSubscribe` answers 410 when the subscription is gone. That is success.
    if code == 410 {
        return Ok(ApiOut { status: "OK".into(), response });
    }
    Err(if status == "UNAUTHORIZED" || code == 401 {
        Error::new(Kind::Auth, text)
    } else if code == 429 {
        let wait: String = message.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
        Error::new(Kind::RateLimited, text).hint(format!("Wait {} seconds. The store limits the requests per hour", if wait.is_empty() { "some" } else { &wait }))
    } else if code == 409 && message.contains("Api module") {
        Error::new(Kind::ApiModuleOff, text).hint("The API module of this store is off. Only the support of Horoshop turns it on. The admin operations work without it")
    } else {
        rejected(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(v: Value) -> Kind {
        read("f", &v).unwrap_err().kind
    }

    #[test]
    fn statuses_become_results_and_errors() {
        assert_eq!(read("f", &json!({"status":"EMPTY","response":[]})).unwrap().status, "EMPTY");
        assert_eq!(kind(json!({"status":"UNAUTHORIZED","response":{"message":"Incorrect auth data"}})), Kind::Auth);
        assert_eq!(kind(json!({"status":"HTTP_ERROR","response":{"code":401,"message":"x"}})), Kind::Auth);
        assert_eq!(kind(json!({"status":"HTTP_ERROR","response":{"code":409,"message":"Api module is not available. Please contact support."}})), Kind::ApiModuleOff);
        assert_eq!(kind(json!({"status":"UNDEFINED_FUNCTION"})), Kind::Rejected);
        let e = read("f", &json!({"status":"HTTP_ERROR","response":{"code":429,"message":"Limit. Retry after 2676 seconds"}})).unwrap_err();
        assert!(e.kind == Kind::RateLimited && e.hint.unwrap().contains("2676"));
        assert!(read("f", &json!({"status":"HTTP_ERROR","response":{"code":410,"message":"gone"}})).is_ok());
    }
}
