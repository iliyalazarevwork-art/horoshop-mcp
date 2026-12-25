//! A small cache of one store: facts that change rarely, like the columns of a list.
//!
//! Each fact has its own file, so two processes do not overwrite each other. A
//! fact is only a shortcut: code that uses one must accept that it is old.

use crate::config::write_private;
use crate::error::Result;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DAY: Duration = Duration::from_secs(24 * 3600);
pub const TEN_MINUTES: Duration = Duration::from_secs(600);

pub struct Memo {
    dir: PathBuf,
    map: Mutex<HashMap<String, (u64, Value)>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Memo {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.join("memo"), map: Mutex::default() }
    }

    fn file(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    pub fn get(&self, key: &str, life: Duration) -> Option<Value> {
        let fresh = |at: u64| now().saturating_sub(at) < life.as_secs();
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, v)) = map.get(key) {
            return fresh(*at).then(|| v.clone());
        }
        let v: Value = serde_json::from_slice(&std::fs::read(self.file(key)).ok()?).ok()?;
        let at = v["at"].as_u64()?;
        let value = v["value"].clone();
        map.insert(key.into(), (at, value.clone()));
        fresh(at).then_some(value)
    }

    pub fn put(&self, key: &str, value: Value) {
        let at = now();
        let _ = write_private(&self.file(key), json!({ "at": at, "value": value }).to_string().as_bytes());
        self.map.lock().unwrap_or_else(|e| e.into_inner()).insert(key.into(), (at, value));
    }

    pub fn forget(&self, key: &str) {
        let _ = std::fs::remove_file(self.file(key));
        self.map.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
    }

    /// Gives the saved fact, or asks for it and saves the answer.
    pub async fn fact<F>(&self, key: &str, life: Duration, ask: F) -> Result<Value>
    where
        F: Future<Output = Result<Value>>,
    {
        if let Some(v) = self.get(key, life) {
            return Ok(v);
        }
        let v = ask.await?;
        self.put(key, v.clone());
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_fact_is_asked_one_time_and_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("horoshop-mcp-memo-{}", std::process::id()));
        let m = Memo::new(&dir);
        assert_eq!(m.fact("a", DAY, async { Ok(json!(1)) }).await.unwrap(), 1);
        assert_eq!(m.fact("a", DAY, async { panic!("asked again") }).await.unwrap(), 1);
        assert_eq!(Memo::new(&dir).get("a", DAY), Some(json!(1)));
        assert_eq!(Memo::new(&dir).get("a", Duration::ZERO), None);
        m.forget("a");
        assert_eq!(Memo::new(&dir).get("a", DAY), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
