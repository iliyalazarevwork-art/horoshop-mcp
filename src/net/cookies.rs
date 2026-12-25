//! A cookie jar for one store. It keeps names and values only: the server talks
//! to one host, so domain and path rules are not necessary.

use reqwest::header::{HeaderMap, SET_COOKIE};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Default)]
pub struct Jar {
    items: Vec<(String, String)>,
    /// True after a change that is not on the disk yet.
    pub dirty: bool,
}

impl Jar {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.items.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, name: &str, value: &str) {
        match self.items.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) if v == value => return,
            Some((_, v)) => *v = value.to_string(),
            None => self.items.push((name.to_string(), value.to_string())),
        }
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.dirty |= !self.items.is_empty();
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn header(&self) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        Some(self.items.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "))
    }

    pub fn absorb(&mut self, headers: &HeaderMap) {
        for line in headers.get_all(SET_COOKIE) {
            let Ok(line) = line.to_str() else { continue };
            let Some((name, value)) = line.split(';').next().and_then(|p| p.split_once('=')) else { continue };
            let (name, value) = (name.trim(), value.trim());
            if name.is_empty() {
                continue;
            }
            let low = line.to_ascii_lowercase();
            if value == "deleted" || low.contains("max-age=0") {
                let before = self.items.len();
                self.items.retain(|(n, _)| n != name);
                self.dirty |= before != self.items.len();
            } else {
                self.set(name, value);
            }
        }
    }

    pub fn to_json(&self) -> Value {
        Value::Object(self.items.iter().map(|(n, v)| (n.clone(), json!(v))).collect::<Map<_, _>>())
    }

    pub fn from_json(v: &Value) -> Self {
        let items = v
            .as_object()
            .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Self { items, dirty: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn headers(lines: &[&'static str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for l in lines {
            h.append(SET_COOKIE, HeaderValue::from_static(l));
        }
        h
    }

    #[test]
    fn a_new_value_replaces_the_old_one_and_an_expired_cookie_goes_away() {
        let mut j = Jar::default();
        j.absorb(&headers(&["API_SESSION_ID=a1; path=/; HttpOnly", "REMEMBERME=x%3D; Max-Age=604800"]));
        assert_eq!(j.header().unwrap(), "API_SESSION_ID=a1; REMEMBERME=x%3D");
        j.absorb(&headers(&["API_SESSION_ID=b2", "REMEMBERME=deleted; expires=Thu, 01-Jan-1970"]));
        assert_eq!(j.header().unwrap(), "API_SESSION_ID=b2");
        assert_eq!(Jar::from_json(&j.to_json()).header(), j.header());
    }
}
