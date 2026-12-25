//! Small pages on this computer for a person: the login and the rules of the agents.
//! What a person types goes from the browser to this process and nowhere else.

use crate::error::{Error, Kind, Result};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_REQUEST: usize = 256 * 1024;
const HTML: &str = "text/html";

/// One address that only the person who started the command knows.
pub struct Page {
    listener: TcpListener,
    port: u16,
    key: String,
}

pub struct Request {
    stream: TcpStream,
    pub post: bool,
    /// The fields of the address and of the form.
    fields: Vec<(String, String)>,
}

impl Page {
    /// Opens the page in the browser and says its address. `what`: what a person does there.
    pub async fn open(what: &str) -> Result<Page> {
        let page = Page::listen().await?;
        let address = page.address();
        eprintln!("Open this page and {what}: {address}");
        open_browser(&address);
        Ok(page)
    }

    async fn listen() -> Result<Page> {
        let fail = |e: std::io::Error| Error::new(Kind::Internal, format!("Cannot open a local port: {e}"));
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(fail)?;
        Ok(Page { port: listener.local_addr().map_err(fail)?.port(), listener, key: secret_key() })
    }

    fn address(&self) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, self.key)
    }

    /// The next request of this page. The random path and the host keep other sites and pages out.
    pub async fn next(&self) -> Request {
        loop {
            let Ok((mut stream, _)) = self.listener.accept().await else { continue };
            let Ok(Some((head, body))) = tokio::time::timeout(Duration::from_secs(10), read_request(&mut stream)).await else { continue };
            let mut first = head.lines().next().unwrap_or("").split(' ');
            let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()));
            if header("host") != Some(&format!("127.0.0.1:{}", self.port)) || path != format!("/{}", self.key) {
                let _ = reply(&mut stream, "404 Not Found", HTML, "", "").await;
                continue;
            }
            let mut fields = decode_form(query.as_bytes());
            fields.extend(decode_form(&body));
            return Request { stream, post: method == "POST", fields };
        }
    }
}

impl Request {
    pub fn get(&self, name: &str) -> &str {
        self.fields.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v.as_str())
    }

    pub fn text(&self, name: &str) -> String {
        self.get(name).trim().to_string()
    }

    /// Every field whose name starts with this, without that start.
    pub fn starting(&self, start: &str) -> impl Iterator<Item = (&str, &str)> {
        self.fields.iter().filter_map(move |(n, v)| Some((n.strip_prefix(start)?, v.as_str())))
    }

    pub async fn html(mut self, html: &str) {
        let _ = reply(&mut self.stream, "200 OK", HTML, "", html).await;
    }

    /// A page with one script. `NONCE` in the text becomes the word that lets it run.
    pub async fn html_with_script(mut self, html: &str) {
        let nonce = secret_key();
        let policy = format!("; script-src 'nonce-{nonce}'; connect-src 'self'");
        let _ = reply(&mut self.stream, "200 OK", HTML, &policy, &html.replace("NONCE", &nonce)).await;
    }

    /// To the same page with this query. After a save the browser can load it again without a second save.
    pub async fn go(mut self, query: &str) {
        let _ = reply(&mut self.stream, &format!("303 See Other\r\nLocation: ?{query}"), HTML, "", "").await;
    }

    pub async fn json(mut self, v: &serde_json::Value) {
        let _ = reply(&mut self.stream, "200 OK", "application/json", "", &v.to_string()).await;
    }
}

fn secret_key() -> String {
    // The hash keys of the standard library come from the random source of the system.
    use std::hash::{BuildHasher, RandomState};
    (0..4).map(|i| format!("{:016x}", RandomState::new().hash_one(i))).collect()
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

async fn reply(stream: &mut TcpStream, status: &str, kind: &str, policy: &str, body: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'{policy}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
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

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A page without a browser window, for the tests of the other modules.
    pub async fn page() -> Page {
        Page::listen().await.unwrap()
    }

    /// Sends a request as a browser does. An empty body is a GET.
    pub async fn send(port: u16, host: &str, path: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let method = if body.is_empty() { "GET" } else { "POST" };
        s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    impl Page {
        /// The port and the secret path.
        pub fn place(&self) -> (u16, String) {
            (self.port, format!("/{}", self.key))
        }
    }

    #[tokio::test]
    async fn only_the_exact_address_opens_the_page() {
        let page = page().await;
        let (port, path) = page.place();
        let host = format!("127.0.0.1:{port}");
        tokio::spawn(async move {
            loop {
                page.next().await.html("the page").await;
            }
        });
        assert!(send(port, &host, &path, "").await.ends_with("the page"));
        // Another site can make a browser send a request here, and it does not know the path.
        for (host, path) in [(host.as_str(), "/"), (host.as_str(), "/index"), ("evil.ua", path.as_str()), (&format!("evil.ua:{port}"), path.as_str())] {
            assert!(send(port, host, path, "").await.starts_with("HTTP/1.1 404"), "{host}{path}");
        }
    }

    #[test]
    fn a_password_with_any_character_survives_the_form() {
        let f = decode_form("login=a%40b.ua&password=p%26%3D%2B+%D1%97%25".as_bytes());
        assert_eq!(f[0].1, "a@b.ua");
        assert_eq!(f[1].1, "p&=+ ї%");
    }
}
