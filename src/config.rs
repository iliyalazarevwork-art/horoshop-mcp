//! Where the stores and the options come from.
//!
//! The model never sees an address with a password. Credentials come from the
//! environment of the process or from a file that only the user can read.

use crate::error::{Error, Kind, Result};
use serde_json::{Map, Value, json};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, PartialEq, Eq)]
pub struct StoreConf {
    pub name: String,
    pub base: String,
    pub login: String,
    pub password: String,
    /// A ready API token instead of a login. Then the admin panel is not available.
    pub token: Option<String>,
    /// The login came from the settings of the AI program and not from the file with the stores.
    pub from_env: bool,
}

impl StoreConf {
    /// What a person does when the store does not accept the login.
    pub fn fix(&self) -> &'static str {
        if self.from_env {
            "Correct them in the settings of the AI program. In Claude Desktop: Settings, Desktop app, Extensions, this extension"
        } else {
            "Run: horoshop-mcp login"
        }
    }
}

// A password must not appear in a log, also by mistake.
impl std::fmt::Debug for StoreConf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StoreConf({} @ {})", self.name, self.base)
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub timeout: Duration,
    /// The longest answer to the model, in bytes.
    pub max_response: usize,
    /// Parallel requests to one store.
    pub parallel: usize,
    /// Attempts for the widgets of the panel that lose writes from time to time.
    pub widget_retry: usize,
    /// The largest body of one catalog import, in bytes.
    pub import_post_limit: usize,
    /// True: a write operation without `dryRun` changes the store at once.
    pub apply_by_default: bool,
    pub read_only: bool,
    /// Which tools the client sees: `all`, `compact`, groups or names.
    pub tools: String,
}

/// Options of the command line. They are stronger than the environment.
#[derive(Debug, Default)]
pub struct Overrides {
    pub tools: Option<String>,
    pub read_only: bool,
    pub store: Option<String>,
    pub stores_file: Option<String>,
}

pub struct Config {
    pub stores: Vec<StoreConf>,
    pub default_store: Option<String>,
    pub options: Options,
    /// Where the stores came from, for error messages.
    pub source: String,
}

fn var(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn number(name: &str) -> Option<usize> {
    var(name)?.parse().ok()
}

fn flag(name: &str) -> bool {
    var(name).is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

impl Options {
    pub fn load(o: &Overrides) -> Self {
        Self {
            timeout: Duration::from_millis(number("HOROSHOP_TIMEOUT_MS").unwrap_or(60_000) as u64),
            max_response: number("HOROSHOP_MAX_RESPONSE_BYTES").or_else(|| number("HOROSHOP_EXPORT_MAX_BYTES")).unwrap_or(40_000).max(1_000),
            parallel: number("HOROSHOP_PARALLEL").unwrap_or(8).clamp(1, 32),
            widget_retry: number("HOROSHOP_WIDGET_RETRY").unwrap_or(5).clamp(1, 20),
            import_post_limit: number("HOROSHOP_IMPORT_POST_LIMIT").unwrap_or(120_000).max(10_000),
            apply_by_default: var("HOROSHOP_WRITE_DEFAULT").is_some_and(|v| v.eq_ignore_ascii_case("apply")),
            read_only: o.read_only || flag("HOROSHOP_READ_ONLY"),
            tools: o.tools.clone().or_else(|| var("HOROSHOP_TOOLS")).unwrap_or_else(|| "all".into()),
        }
    }
}

impl Config {
    pub fn load(o: &Overrides) -> Result<Config> {
        let options = Options::load(o);
        let default_store = o.store.clone().or_else(|| var("HOROSHOP_DEFAULT_STORE"));
        let file = |path: String| {
            let text = fs::read_to_string(&path).map_err(|e| Error::new(Kind::Config, format!("Cannot read the file with the stores {path}: {e}")))?;
            Ok::<_, Error>((parse_stores(&text, &path)?, path))
        };
        let (stores, source) = if let Some(path) = &o.stores_file {
            file(path.clone())?
        } else if let Some(text) = var("HOROSHOP_STORES") {
            (parse_stores(&text, "HOROSHOP_STORES")?, "HOROSHOP_STORES".to_string())
        } else if let Some(path) = var("HOROSHOP_STORES_FILE") {
            file(path)?
        } else if let Some(base) = var("HOROSHOP_BASE_URL").or_else(|| var("HOROSHOP_DOMAIN")) {
            let one = StoreConf {
                name: default_store.clone().unwrap_or_else(|| "default".into()),
                base: base_url(&base)?,
                login: var("HOROSHOP_LOGIN").unwrap_or_default(),
                password: var("HOROSHOP_PASSWORD").unwrap_or_default(),
                token: var("HOROSHOP_TOKEN"),
                from_env: true,
            };
            (vec![one], "HOROSHOP_BASE_URL".to_string())
        } else {
            let path = stores_file();
            match fs::read_to_string(&path) {
                Ok(text) => (parse_stores(&text, &path.display().to_string())?, path.display().to_string()),
                Err(_) => (Vec::new(), path.display().to_string()),
            }
        };
        if let Some(d) = &default_store
            && !stores.is_empty()
            && !stores.iter().any(|s| &s.name == d)
        {
            return Err(Error::new(Kind::Config, format!("The default store is «{d}», but the stores are: {}", names(&stores))));
        }
        Ok(Config { stores, default_store, options, source })
    }
}

pub fn names(stores: &[StoreConf]) -> String {
    stores.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// `{"myshop":{"baseUrl":"https://…","login":"…","password":"…"}}`
pub fn parse_stores(text: &str, source: &str) -> Result<Vec<StoreConf>> {
    let bad = |m: String| Error::new(Kind::Config, format!("{source}: {m}"));
    let root: Value = serde_json::from_str(text).map_err(|e| bad(format!("not valid JSON ({e})")))?;
    let map = root.get("stores").and_then(Value::as_object).or_else(|| root.as_object()).ok_or_else(|| bad("expected an object «name → store»".into()))?;
    let mut out = Vec::with_capacity(map.len());
    for (name, v) in map {
        let get = |keys: &[&str]| keys.iter().find_map(|k| v.get(*k)).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let base = get(&["baseUrl", "base_url", "url", "domain"]).ok_or_else(|| bad(format!("store «{name}» has no baseUrl")))?;
        out.push(StoreConf {
            name: name.clone(),
            base: base_url(&base)?,
            login: get(&["login", "username"]).unwrap_or_default(),
            password: v.get("password").and_then(Value::as_str).unwrap_or_default().to_string(),
            token: get(&["token"]),
            from_env: false,
        });
    }
    Ok(out)
}

/// Accepts `shop.ua`, `https://shop.ua/`, `https://shop.ua/edit/` and gives `https://shop.ua`.
pub fn base_url(input: &str) -> Result<String> {
    let s = input.trim();
    let (scheme, rest) = s.split_once("://").unwrap_or(("https", s));
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    let host_ok = !host.is_empty() && !host.contains(['@', ' ', '\\']) && (host.contains('.') || host.starts_with("localhost"));
    let local = host.starts_with("127.0.0.1") || host.starts_with("localhost");
    if !host_ok || !(scheme == "https" || (scheme == "http" && local)) {
        return Err(Error::new(Kind::Config, format!("«{input}» is not a store address. Example: https://myshop.com.ua")));
    }
    Ok(format!("{scheme}://{host}"))
}

fn home() -> PathBuf {
    var("HOME").or_else(|| var("USERPROFILE")).map_or_else(|| PathBuf::from("."), PathBuf::from)
}

pub fn config_dir() -> PathBuf {
    var("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| var("APPDATA").map(PathBuf::from)).unwrap_or_else(|| home().join(".config")).join("horoshop-mcp")
}

pub fn cache_dir() -> PathBuf {
    var("HOROSHOP_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|| {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| var("LOCALAPPDATA").map(PathBuf::from))
            .unwrap_or_else(|| home().join(".cache"))
            .join("horoshop-mcp")
    })
}

pub fn stores_file() -> PathBuf {
    config_dir().join("stores.json")
}

/// Adds or replaces one store in the file of the user.
pub fn save_store(s: &StoreConf) -> Result<PathBuf> {
    let path = stores_file();
    let mut root: Map<String, Value> = match fs::read_to_string(&path) {
        Ok(t) => serde_json::from_str(&t)
            .map_err(|e| Error::new(Kind::Config, format!("{}: {e}. Repair the file by hand, this command does not overwrite it", path.display())))?,
        Err(_) => Map::new(),
    };
    let mut one = json!({ "baseUrl": s.base, "login": s.login, "password": s.password });
    if let Some(t) = &s.token {
        one["token"] = json!(t);
    }
    match root.get_mut("stores").and_then(Value::as_object_mut) {
        Some(inner) => inner.insert(s.name.clone(), one),
        None => root.insert(s.name.clone(), one),
    };
    let text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    write_private(&path, text.as_bytes()).map_err(|e| Error::new(Kind::Config, format!("Cannot write {}: {e}", path.display())))?;
    Ok(path)
}

/// True when the rights of the file let other users of the computer read it.
#[cfg(unix)]
pub fn others_can_read(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
}

#[cfg(not(unix))]
pub fn others_can_read(_: &Path) -> bool {
    false
}

/// Writes a file that only the user can read, in one step: another process sees
/// the old content or the new one, never a half.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(Path::new("."));
    if !dir.exists() {
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(bytes)?;
    drop(f);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_in_any_form_gives_the_origin() {
        for s in ["shop.ua", "https://shop.ua/", "https://Shop.ua/edit/?x=1", " shop.ua. "] {
            assert_eq!(base_url(s).unwrap(), "https://shop.ua");
        }
        assert_eq!(base_url("http://127.0.0.1:8080/x").unwrap(), "http://127.0.0.1:8080");
        for s in ["", "shop", "http://shop.ua", "https://user@evil.ua", "ftp://shop.ua"] {
            assert!(base_url(s).is_err(), "{s}");
        }
    }

    #[test]
    fn the_file_format_of_the_other_server_works() {
        let s = parse_stores(r#"{"a":{"baseUrl":"https://a.ua/","login":"l","password":" p "},"b":{"domain":"b.ua","token":"t"}}"#, "x").unwrap();
        assert_eq!((s[0].name.as_str(), s[0].base.as_str(), s[0].password.as_str()), ("a", "https://a.ua", " p "));
        assert_eq!(s[1].token.as_deref(), Some("t"));
        assert!(!format!("{:?}", s[0]).contains(" p "));
        assert!(parse_stores("[]", "x").is_err());
    }
}
