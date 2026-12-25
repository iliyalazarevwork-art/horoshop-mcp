//! Request bodies: urlencoded and multipart.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Encodes like a browser form does: a space is «+», UTF-8 goes as %XX.
pub fn form_encode<K: AsRef<str>, V: AsRef<str>>(fields: &[(K, V)]) -> String {
    let mut out = String::with_capacity(fields.len() * 32);
    for (i, (k, v)) in fields.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        encode_into(&mut out, k.as_ref());
        out.push('=');
        encode_into(&mut out, v.as_ref());
    }
    out
}

fn encode_into(out: &mut String, s: &str) {
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
}

/// Encodes one value for a query string.
pub fn query_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    encode_into(&mut out, s);
    out.replace('+', "%20")
}

/// `%D0%B0` → `а`. A text that is not UTF-8 after that stays as it was.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// A real file for an `<input type=file>`.
#[derive(Debug, Clone)]
pub struct File {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

pub struct Multipart {
    boundary: String,
    body: Vec<u8>,
}

impl Default for Multipart {
    fn default() -> Self {
        Self::new()
    }
}

impl Multipart {
    pub fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let boundary = format!("----horoshop{now:x}{:x}", SEQ.fetch_add(1, Ordering::Relaxed));
        Self { boundary, body: Vec::with_capacity(16 * 1024) }
    }

    fn open(&mut self, name: &str) {
        let name = name.replace('"', "%22").replace(['\r', '\n'], " ");
        self.body.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"{name}\"", self.boundary).as_bytes());
    }

    pub fn text(&mut self, name: &str, value: &str) -> &mut Self {
        self.open(name);
        self.body.extend_from_slice(b"\r\n\r\n");
        self.body.extend_from_slice(value.as_bytes());
        self.body.extend_from_slice(b"\r\n");
        self
    }

    pub fn file(&mut self, name: &str, file: &File) -> &mut Self {
        self.open(name);
        let filename = file.filename.replace('"', "%22").replace(['\r', '\n'], " ");
        let content_type = file.content_type.replace(['\r', '\n'], " ");
        self.body.extend_from_slice(format!("; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n").as_bytes());
        self.body.extend_from_slice(&file.bytes);
        self.body.extend_from_slice(b"\r\n");
        self
    }

    /// The part that a browser sends for a file input that nobody touched.
    pub fn empty_file(&mut self, name: &str) -> &mut Self {
        self.file(name, &File { filename: String::new(), content_type: "application/octet-stream".into(), bytes: Vec::new() })
    }

    /// Returns the content type and the body.
    pub fn finish(mut self) -> (String, Vec<u8>) {
        self.body.extend_from_slice(format!("--{}--\r\n", self.boundary).as_bytes());
        (format!("multipart/form-data; boundary={}", self.boundary), self.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_text_is_decoded() {
        assert_eq!(percent_decode("/a%20%D1%8F/100%"), "/a я/100%");
        assert_eq!(percent_decode("%FF"), "%FF");
    }

    #[test]
    fn urlencoded_matches_a_browser() {
        assert_eq!(
            form_encode(&[("names[3][title]", "Кава & чай"), ("a", "1 2")]),
            "names%5B3%5D%5Btitle%5D=%D0%9A%D0%B0%D0%B2%D0%B0+%26+%D1%87%D0%B0%D0%B9&a=1+2"
        );
        assert_eq!(query_encode("a b/ї"), "a%20b%2F%D1%97");
    }

    #[test]
    fn multipart_keeps_order_and_repeated_names() {
        let mut m = Multipart::new();
        m.text("f[]", "1").text("f[]", "2").empty_file("extra[image][file]");
        let (ct, body) = m.finish();
        let s = String::from_utf8(body).unwrap();
        assert!(ct.starts_with("multipart/form-data; boundary=----horoshop"));
        assert_eq!(s.matches("name=\"f[]\"").count(), 2);
        assert!(s.find("\r\n\r\n1\r\n").unwrap() < s.find("\r\n\r\n2\r\n").unwrap());
        assert!(s.contains("name=\"extra[image][file]\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n"));
        assert!(s.ends_with("--\r\n"));
    }

    #[test]
    fn a_quote_or_a_line_break_cannot_add_a_header() {
        let mut m = Multipart::new();
        m.text("a\"\r\nX: 1", "v");
        let s = String::from_utf8(m.finish().1).unwrap();
        assert!(!s.contains("\r\nX: 1"));
    }
}
