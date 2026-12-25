//! `horoshop-mcp login`: a small page on this computer where a person enters the
//! store, the login and the password. The password goes from the browser to this
//! process and into a private file. It does not go into a chat or a shell history.

use crate::access::{Level, Rights};
use crate::config::{self, StoreConf};
use crate::connect;
use crate::error::{Error, Kind, Result};
use crate::store::Store;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const WAIT: Duration = Duration::from_secs(60 * 60);
const MAX_REQUEST: usize = 64 * 1024;

pub async fn run(name: Option<&str>, url: Option<&str>) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| Error::new(Kind::Internal, format!("Cannot open a local port: {e}")))?;
    let port = listener.local_addr().map_err(|e| Error::new(Kind::Internal, e.to_string()))?.port();
    let key = secret_key()?;
    let page = format!("http://127.0.0.1:{port}/{key}");
    eprintln!("Open this page and enter the store: {page}");
    open_browser(&page);
    let work = async {
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            if let Some(s) = serve(stream, port, &key, name, url).await {
                return s;
            }
        }
    };
    let saved = tokio::time::timeout(WAIT, work).await.map_err(|_| Error::new(Kind::Config, "Nobody entered the store in one hour"))?;
    println!("Saved store «{}» ({}) in {}", saved.name, saved.base, config::stores_file().display());
    println!("Access of the AI: {}. Change it: {} access {}", saved.access, connect::program(), saved.name);
    println!("Next: {} connect. It prints what to write in Claude, Cursor and other programs", connect::program());
    Ok(())
}

fn secret_key() -> Result<String> {
    // The hash keys of the standard library come from the random source of the system.
    use std::hash::{BuildHasher, RandomState};
    Ok((0..4).map(|i| format!("{:016x}", RandomState::new().hash_one(i))).collect())
}

fn open_browser(url: &str) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd).arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

/// What a person fills in, except the password: that never goes back to the page.
#[derive(Default)]
struct Entry {
    name: String,
    url: String,
    login: String,
    /// Nobody chooses for the person, so an empty choice is an error.
    level: Option<Level>,
}

/// Answers one request. Gives the store after a successful save.
async fn serve(mut stream: TcpStream, port: u16, key: &str, name: Option<&str>, url: Option<&str>) -> Option<StoreConf> {
    let (head, body) = tokio::time::timeout(Duration::from_secs(10), read_request(&mut stream)).await.ok()??;
    let mut first = head.lines().next()?.split(' ');
    let (method, path) = (first.next()?, first.next()?);
    let host = head.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim()))?;
    // The random path and the host check keep other sites and other pages out.
    if host != format!("127.0.0.1:{port}") || path != format!("/{key}") {
        let _ = reply(&mut stream, "404 Not Found", "").await;
        return None;
    }
    if method != "POST" {
        let level = name.and_then(config::saved_store).map(|s| s.access.main());
        let entry = Entry { name: name.unwrap_or("").into(), url: url.unwrap_or("").into(), level, ..Entry::default() };
        let _ = reply(&mut stream, "200 OK", &form_page(&entry, "")).await;
        return None;
    }
    let fields = decode_form(&body);
    let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let text = |k: &str| get(k).trim().to_string();
    let level = CHOICES.iter().map(|(l, ..)| *l).find(|l| l.name() == get("access"));
    let entry = Entry { name: text("name"), url: text("url"), login: text("login"), level };
    match check(&entry, get("password")).await {
        Ok((s, notes)) => {
            let _ = reply(&mut stream, "200 OK", &done_page(&s, &notes)).await;
            Some(s)
        }
        Err(e) => {
            let text = format!("{} {}", e.message, e.hint.unwrap_or_default());
            let page = form_page(&entry, &text);
            let _ = reply(&mut stream, "200 OK", &page).await;
            None
        }
    }
}

/// Tries the panel and the API at the same time, saves when one of them works.
async fn check(entry: &Entry, password: &str) -> Result<(StoreConf, Vec<String>)> {
    let base = config::base_url(&entry.url)?;
    if entry.login.is_empty() || password.is_empty() {
        return Err(Error::new(Kind::Config, "Введіть логін і пароль"));
    }
    let level = entry.level.ok_or_else(|| Error::new(Kind::Config, "Виберіть, що може робити ШІ"))?;
    let host = base.split("://").nth(1).unwrap_or("store");
    let name = if entry.name.is_empty() { host.split('.').next().unwrap_or(host).to_string() } else { entry.name.clone() };
    let access = chosen(level, config::saved_store(&name).map(|s| s.access));
    let conf = StoreConf { name, base, login: entry.login.clone(), password: password.into(), token: None, access, from_env: false };
    let store = Store::new(conf.clone(), std::sync::Arc::new(config::Options::load(&config::Overrides::default())?))?;
    let (admin, api) = tokio::join!(store.admin.log_in(None), store.api.check());
    let mut notes = Vec::new();
    match &admin {
        Ok(()) => notes.push("✅ Адмінка: вхід працює".to_string()),
        Err(e) => notes.push(format!("⚠️ Адмінка: {}", e.message)),
    }
    match &api {
        Ok(()) => notes.push("✅ API: вхід працює".to_string()),
        Err(e) => notes.push(format!("⚠️ API: {}. {}", e.message, e.hint.clone().unwrap_or_default())),
    }
    if let (Err(e), Err(_)) = (admin, api) {
        return Err(e);
    }
    config::save_store(&conf)?;
    Ok((conf, notes))
}

/// The page knows two levels. A person wrote the exceptions on purpose, so after a new
/// login they stay: the page can close more and never opens them.
fn chosen(level: Level, saved: Option<Rights>) -> Rights {
    let new = Rights::same(level);
    saved.filter(|r| !r.is_plain()).map_or(new, |r| r.and(new))
}

async fn read_request(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 || buf.len() + n > MAX_REQUEST {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&buf[..end]).into_owned();
        let len: usize = head
            .lines()
            .find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))
            .unwrap_or(0);
        if len > MAX_REQUEST {
            return None;
        }
        if buf.len() >= end + 4 + len {
            let body = buf[end + 4..end + 4 + len].to_vec();
            return Some((head, body));
        }
    }
}

async fn reply(stream: &mut TcpStream, status: &str, html: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
        html.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(html.as_bytes()).await?;
    stream.shutdown().await
}

fn decode_form(body: &[u8]) -> Vec<(String, String)> {
    let unescape = |s: &str| {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' => match b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(c) => {
                        out.push(c);
                        i += 2;
                    }
                    None => out.push(b'%'),
                },
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    String::from_utf8_lossy(body).split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (unescape(k), unescape(v))).collect()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const STYLE: &str = "<!doctype html><html lang=uk><meta charset=utf-8><meta name=viewport content='width=device-width'><title>Horoshop MCP</title><style>
body{font:16px/1.5 system-ui,sans-serif;background:#f4f4f7;color:#1c1b22;display:grid;place-items:center;min-height:100vh;margin:0}
main{background:#fff;border-radius:16px;padding:32px;width:min(400px,calc(100vw - 32px));box-sizing:border-box;box-shadow:0 8px 32px #0001}
h1{font-size:22px;margin:0 0 4px}p{margin:0 0 20px;color:#5b5966}label{display:block;margin:0 0 14px;font-weight:600;font-size:14px}
input{display:block;width:100%;box-sizing:border-box;font:16px system-ui;padding:11px 12px;margin-top:5px;border:1px solid #c9c7d1;border-radius:10px}
input:focus{outline:3px solid #7a5cff55;border-color:#6a4cff}button{width:100%;font:600 16px system-ui;padding:13px;border:0;border-radius:10px;background:#5b3df5;color:#fff;cursor:pointer}
small{display:block;font-weight:400;color:#5b5966;margin-top:4px}fieldset{border:0;padding:0;margin:0 0 18px}legend{padding:0;font-weight:600;font-size:14px}
.way{display:flex;gap:12px;align-items:flex-start;margin:8px 0 0;padding:12px;border:1px solid #c9c7d1;border-radius:10px;cursor:pointer}.way:has(:checked){border-color:#6a4cff;box-shadow:0 0 0 1px #6a4cff}
.way input{width:18px;height:18px;margin:2px 0 0;flex:none;accent-color:#5b3df5}.way small{margin-top:2px}code{background:#f0eff5;border-radius:6px;padding:2px 6px;white-space:nowrap}.err{background:#fdecec;color:#8c1d18;padding:12px 14px;border-radius:10px;margin:0 0 18px}li{margin:6px 0}
@media(prefers-color-scheme:dark){body{background:#17161c;color:#eeedf3}main{background:#23212b}p,small{color:#aaa7b8}input{background:#17161c;color:#eeedf3;border-color:#45424f}.way{border-color:#45424f}.way:has(:checked){border-color:#a08bff;box-shadow:0 0 0 1px #a08bff}.way input{accent-color:#a08bff}code{background:#35323f}.err{background:#4a1f1f;color:#ffd9d6}}
</style><main>";

/// What a person can choose on the page. More exact rules: `horoshop-mcp access`.
const CHOICES: &[(Level, &str, &str)] = &[
    (Level::Read, "Тільки читати", "Показує замовлення, товари та звіти. Нічого не змінює."),
    (Level::Write, "Читати і змінювати", "Перед зміною показує план і чекає вашої згоди."),
];

fn form_page(e: &Entry, error: &str) -> String {
    let err = if error.is_empty() { String::new() } else { format!("<div class=err role=alert>{}</div>", esc(error)) };
    let focus = |empty: bool| if empty { " autofocus" } else { "" };
    let way = |(level, title, about): &(Level, &str, &str)| {
        let on = if e.level == Some(*level) { " checked" } else { "" };
        format!("<label class=way><input type=radio name=access value={} required{on}><span>{title}<small>{about}</small></span></label>", level.name())
    };
    let ways: String = CHOICES.iter().map(way).collect();
    format!(
        "{STYLE}<h1>Підключити магазин</h1><p>Дані лишаються на цьому компʼютері.</p>{err}<form method=post autocomplete=off>
<label>Адреса магазину<input name=url required placeholder='myshop.com.ua' value=\"{}\"{}></label>
<label>Логін<input name=login required value=\"{}\"{}><small>Поле «Логін» з картки адміна. Пошта працює лише для адмінки, не для API.</small></label>
<label>Пароль<input name=password type=password required></label>
<label>Коротка назва<input name=name placeholder='myshop' value=\"{}\"><small>Так магазин називає помічник.</small></label>
<fieldset><legend>Що може робити ШІ</legend>{ways}</fieldset>
<button>Перевірити і зберегти</button></form></main>",
        esc(&e.url),
        focus(e.url.is_empty()),
        esc(&e.login),
        focus(!e.url.is_empty()),
        esc(&e.name),
    )
}

fn done_page(s: &StoreConf, notes: &[String]) -> String {
    let list: String = notes.iter().map(|n| format!("<li>{}</li>", esc(n))).collect();
    let plain = CHOICES.iter().find(|(level, ..)| s.access == Rights::same(*level));
    let access = plain.map_or_else(|| format!("права за розділами, {}", s.access), |(_, title, _)| title.to_lowercase());
    format!(
        "{STYLE}<h1>Магазин «{}» підключено</h1><p>{}</p><ul style='padding-left:0;list-style:none'>{list}</ul><p>ШІ може: {access}. Інші права, наприклад окремо для замовлень: <code>horoshop-mcp access</code></p><p>Цю вкладку можна закрити.</p></main>",
        esc(&s.name),
        esc(&s.base)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_with_any_character_survives_the_form() {
        let f = decode_form("login=a%40b.ua&password=p%26%3D%2B+%D1%97%25".as_bytes());
        assert_eq!(f[0].1, "a@b.ua");
        assert_eq!(f[1].1, "p&=+ ї%");
    }

    #[test]
    fn the_page_never_shows_the_password_and_escapes_input() {
        let e = Entry { name: "\"><script>".into(), ..Entry::default() };
        let p = form_page(&e, "<b>");
        assert!(!p.contains("<script>") && !p.contains("<b>"));
    }

    #[test]
    fn nobody_chooses_the_access_for_a_person() {
        assert!(!form_page(&Entry::default(), "").contains(" checked"));
        let again = form_page(&Entry { level: Some(Level::Read), ..Entry::default() }, "Пароль не підходить");
        assert!(again.contains("value=read required checked") && !again.contains("value=write required checked"), "the choice stays after an error");
    }

    #[test]
    fn a_new_login_never_opens_what_a_person_closed() {
        let rule = |t: &str| Rights::parse(t).unwrap();
        for (saved, level, now) in [
            ("write,orders:off", Level::Write, "write,orders:off"),
            ("write,orders:off", Level::Read, "read,orders:off"),
            ("read,content:write", Level::Read, "read"),
            ("read,content:write", Level::Write, "read,content:write"),
            ("read", Level::Write, "write"),
        ] {
            assert_eq!(chosen(level, Some(rule(saved))).to_string(), now, "{saved}");
        }
        assert_eq!(chosen(Level::Read, None).to_string(), "read");
    }
}
