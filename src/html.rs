//! A small HTML scanner that does not build a tree.
//!
//! The admin panel sends broken markup: forms inside tables, attributes that
//! appear two times, rows that end with `</tr></td>`. A tree parser repairs such
//! pages and loses whole forms on the way. This scanner reads tags in the order
//! of the source, so it loses nothing, and one pass over 600 KB takes about a
//! millisecond.

use crate::entities;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy)]
pub struct Tag<'a> {
    pub name: &'a str,
    pub close: bool,
    /// The byte range of the tag in the source, with the angle brackets.
    pub start: usize,
    pub end: usize,
    attrs: &'a str,
}

impl<'a> Tag<'a> {
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    pub fn opens(&self, name: &str) -> bool {
        !self.close && self.is(name)
    }

    pub fn closes(&self, name: &str) -> bool {
        self.close && self.is(name)
    }

    /// The decoded value. An attribute without a value gives an empty string.
    /// When an attribute appears two times, the first one wins, like in a browser.
    pub fn attr(&self, name: &str) -> Option<Cow<'a, str>> {
        self.raw_attr(name).map(decode)
    }

    pub fn raw_attr(&self, name: &str) -> Option<&'a str> {
        Attrs { src: self.attrs, pos: 0 }.find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }

    pub fn has(&self, name: &str) -> bool {
        self.raw_attr(name).is_some()
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.raw_attr("class").is_some_and(|c| c.split_ascii_whitespace().any(|x| x == class))
    }

    pub fn attrs(&self) -> impl Iterator<Item = (&'a str, &'a str)> + use<'a> {
        Attrs { src: self.attrs, pos: 0 }
    }

    pub fn self_closing(&self) -> bool {
        self.attrs.trim_end().ends_with('/')
    }
}

/// Iterates over the attributes of one tag. The values are still encoded.
struct Attrs<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Iterator for Attrs<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let b = self.src.as_bytes();
        let mut i = self.pos;
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let (name, value, next) = attr_at(self.src, i);
        self.pos = next.max(i + 1);
        Some((name, value))
    }
}

/// Reads one attribute that starts at `i`. Returns the name, the raw value and
/// the position after it.
fn attr_at(src: &str, i: usize) -> (&str, &str, usize) {
    let b = src.as_bytes();
    let mut j = i;
    while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' && (b[j] != b'=' || j == i) {
        j += 1;
    }
    let name = &src[i..j];
    let mut k = j;
    while k < b.len() && b[k].is_ascii_whitespace() {
        k += 1;
    }
    if k >= b.len() || b[k] != b'=' {
        return (name, "", j);
    }
    k += 1;
    while k < b.len() && b[k].is_ascii_whitespace() {
        k += 1;
    }
    if k >= b.len() {
        return (name, "", k);
    }
    if b[k] == b'"' || b[k] == b'\'' {
        let q = b[k] as char;
        let start = k + 1;
        return match src[start..].find(q) {
            Some(n) => (name, &src[start..start + n], start + n + 1),
            None => (name, &src[start..], src.len()),
        };
    }
    let start = k;
    while k < b.len() && !b[k].is_ascii_whitespace() && b[k] != b'>' {
        k += 1;
    }
    (name, &src[start..k], k)
}

/// Iterates over the tags of a document. The text inside `script`, `style`,
/// `textarea` and `title` is never read as markup, comments are skipped.
#[derive(Clone)]
pub struct Tags<'a> {
    src: &'a str,
    pos: usize,
    raw: Option<&'a str>,
}

pub fn tags(src: &str) -> Tags<'_> {
    Tags { src, pos: 0, raw: None }
}

pub fn tags_from(src: &str, pos: usize) -> Tags<'_> {
    Tags { src, pos, raw: None }
}

fn is_raw_text(name: &str) -> bool {
    ["script", "style", "textarea", "title"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        let src = self.src;
        let b = src.as_bytes();
        if let Some(name) = self.raw.take() {
            self.pos = find_close(src, self.pos, name).unwrap_or(src.len());
        }
        loop {
            let lt = self.pos + src.get(self.pos..)?.find('<')?;
            let rest = &src[lt..];
            if rest.starts_with("<!--") {
                self.pos = rest[4..].find("-->").map_or(src.len(), |n| lt + 4 + n + 3);
                continue;
            }
            let next = b.get(lt + 1).copied().unwrap_or(b' ');
            let close = next == b'/';
            let name_at = lt + 1 + usize::from(close);
            if !b.get(name_at).is_some_and(u8::is_ascii_alphabetic) {
                // «<!doctype», «<?xml» or a plain «<» in the text.
                self.pos = if next == b'!' || next == b'?' { rest.find('>').map_or(src.len(), |n| lt + n + 1) } else { lt + 1 };
                continue;
            }
            let mut i = name_at;
            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
                i += 1;
            }
            let name = &src[name_at..i];
            let attrs_at = i;
            while i < b.len() && b[i] != b'>' {
                if b[i].is_ascii_whitespace() || b[i] == b'/' {
                    i += 1;
                } else {
                    i = attr_at(src, i).2.max(i + 1);
                }
            }
            let i = i.min(b.len());
            let end = (i + 1).min(b.len());
            self.pos = end;
            if !close && is_raw_text(name) {
                self.raw = Some(name);
            }
            return Some(Tag { name, close, start: lt, end, attrs: &src[attrs_at..i] });
        }
    }
}

fn find_close(src: &str, from: usize, name: &str) -> Option<usize> {
    let mut at = from;
    while let Some(n) = src.get(at..)?.find("</") {
        let p = at + n;
        if src.get(p + 2..p + 2 + name.len()).is_some_and(|s| s.eq_ignore_ascii_case(name)) {
            return Some(p);
        }
        at = p + 2;
    }
    None
}

/// The source between an open tag and its own close tag.
pub fn inner<'a>(src: &'a str, open: &Tag<'a>) -> &'a str {
    &src[open.end..close_of(src, open).map_or(src.len(), |t| t.start)]
}

/// The close tag that belongs to `open`. Nested elements with the same name are counted.
pub fn close_of<'a>(src: &'a str, open: &Tag<'a>) -> Option<Tag<'a>> {
    let mut depth = 1usize;
    let mut it = tags_from(src, open.end);
    if is_raw_text(open.name) {
        it.raw = Some(open.name);
    }
    for t in it {
        if !t.is(open.name) {
            continue;
        }
        if t.close {
            depth -= 1;
            if depth == 0 {
                return Some(t);
            }
        } else if !t.self_closing() {
            depth += 1;
        }
    }
    None
}

pub fn by_id<'a>(src: &'a str, id: &str) -> Option<Tag<'a>> {
    tags(src).find(|t| !t.close && t.raw_attr("id") == Some(id))
}

/// The visible text: no scripts, no styles, entities decoded, one space between words.
pub fn text(src: &str) -> String {
    let mut raw = String::with_capacity(src.len() / 2);
    let mut at = 0;
    let mut skip: Option<&str> = None;
    for t in tags(src) {
        if skip.is_none() && t.start > at {
            raw.push_str(&src[at..t.start]);
        }
        at = t.end;
        if t.is("script") || t.is("style") {
            skip = if t.close { None } else { Some(t.name) };
        }
        raw.push(' ');
    }
    if skip.is_none() && at < src.len() {
        raw.push_str(&src[at..]);
    }
    squeeze(&decode(&raw))
}

/// Collapses every run of white space, the non-breaking one too, into one space.
pub fn squeeze(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for w in s.split(|c: char| c.is_whitespace() || c == '\u{a0}').filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Decodes character references. An unknown one stays as it is.
pub fn decode(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match reference(rest) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn reference(s: &str) -> Option<(char, usize)> {
    let end = s.bytes().take(34).position(|b| b == b';')?;
    let body = &s[1..end];
    let c = if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        char::from_u32(code).filter(|c| *c != '\0')?
    } else {
        entities::lookup(body)?
    };
    Some((c, end + 1))
}

/// The value of a JavaScript string assignment such as `GLOBAL_CSRF_TOKEN: 'ab12'`
/// or `window.AUTH_TOKEN = "…"`.
pub fn js_string<'a>(src: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = src[from..].find(name) {
        let after = from + i + name.len();
        let rest = src[after..].trim_start_matches(['\'', '"', ']']).trim_start();
        if let Some(v) = rest.strip_prefix([':', '=']).map(str::trim_start)
            && let Some(q) = v.chars().next().filter(|c| *c == '\'' || *c == '"')
            && let Some(end) = v[1..].find(q)
        {
            return Some(&v[1..=end]);
        }
        from = after;
    }
    None
}

/// The balanced `{…}` or `[…]` that follows `marker`. Strings are skipped.
pub fn js_block<'a>(src: &'a str, marker: &str) -> Option<&'a str> {
    let at = src.find(marker)? + marker.len();
    let start = at + src[at..].find(['{', '['])?;
    let b = src.as_bytes();
    let (mut depth, mut quote, mut escaped) = (0usize, 0u8, false);
    for (i, &c) in b.iter().enumerate().skip(start) {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote {
                quote = 0;
            }
            continue;
        }
        match c {
            b'"' | b'\'' | b'`' => quote = c,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&src[start..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_in_every_style_of_the_admin() {
        let s = r#"<input type=text class="a b" class='c' name='names[1][x]' value="5 &gt; 3 &quot;q&quot;" checked data-x=it's>"#;
        let t = tags(s).next().unwrap();
        assert_eq!(t.attr("name").unwrap(), "names[1][x]");
        assert_eq!(t.attr("value").unwrap(), "5 > 3 \"q\"");
        assert_eq!(t.raw_attr("class"), Some("a b"));
        assert!(t.has("checked") && !t.has("disabled"));
        assert_eq!(t.raw_attr("data-x"), Some("it's"));
        assert_eq!(t.end, s.len());
    }

    #[test]
    fn markup_inside_text_is_not_markup() {
        let s = "<!-- <form> --><script>var a='<form name=x>';</script><textarea name=t><form></textarea><form id=real>";
        let names: Vec<_> = tags(s).filter(|t| !t.close).map(|t| t.name).collect();
        assert_eq!(names, ["script", "textarea", "form"]);
        assert_eq!(tags(s).filter(|t| t.opens("form")).count(), 1);
    }

    #[test]
    fn a_greater_sign_inside_a_quoted_attribute_does_not_end_the_tag() {
        let s = r#"<a onclick="run(() => go())" href=/x>T</a>"#;
        let t = tags(s).next().unwrap();
        assert_eq!(t.raw_attr("href"), Some("/x"));
        assert_eq!(inner(s, &t), "T");
    }

    #[test]
    fn inner_counts_nested_elements() {
        let s = "<div id=a><div>1</div><div>2</div></div><div>3</div>";
        assert_eq!(inner(s, &by_id(s, "a").unwrap()), "<div>1</div><div>2</div>");
    }

    #[test]
    fn text_has_no_scripts_and_decodes_references() {
        assert_eq!(text("<td><span>299.00</span><script>$('x').y({a:1})</script> грн&nbsp;&laquo;Ок&raquo;</td>"), "299.00 грн «Ок»");
        assert_eq!(decode("a &unknown; &#39;b&#x27; & c"), "a &unknown; 'b' & c");
    }

    #[test]
    fn javascript_values() {
        let s = r#"<script>var X = {"GLOBAL_CSRF_TOKEN": 'ab12'}; window.AUTH_TOKEN = "tok"; const json = {"a":{"b":"}"},"c":[1,2]};</script>"#;
        assert_eq!(js_string(s, "GLOBAL_CSRF_TOKEN"), Some("ab12"));
        assert_eq!(js_string(s, "AUTH_TOKEN"), Some("tok"));
        assert_eq!(js_string(s, "MISSING"), None);
        assert_eq!(js_block(s, "const json ="), Some(r#"{"a":{"b":"}"},"c":[1,2]}"#));
    }

    #[test]
    fn broken_markup_never_panics() {
        for s in ["<", "<a", "<a b", "<a b=", "<a b='", "</", "<!--", "<script>", "<textarea>x", "&", "&#;", "<a b=\"ї", "<ї>", "x<y"] {
            let _ = tags(s).count();
            let _ = text(s);
            let _ = decode(s);
        }
    }
}
