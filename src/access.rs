//! What an AI may do with a store: nothing, read, or read and change, section by section.
//!
//! Two limits work together and the lower one wins. The access of a store belongs to its
//! owner and is the same for every AI. The access of a program is in the settings of one AI.

use crate::error::{Error, Kind, Result};
use crate::hub::META;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// The data of the section does not go to the model.
    Off,
    /// Reads, and the plan of a change.
    Read,
    /// Reads and changes.
    Write,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Off, Level::Read, Level::Write];

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Read => "read",
            Level::Write => "write",
        }
    }

    fn parse(word: &str) -> Result<Level> {
        Level::ALL.into_iter().find(|l| l.name() == word).ok_or_else(|| wrong(format!("«{word}» is not a level")).hint("Levels: off, read, write"))
    }
}

/// A part of a store that a person can open or close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Orders,
    Customers,
    Products,
    Content,
    Design,
    Settings,
}

impl Section {
    /// For a call that can touch any data of the store.
    pub const ALL: &'static [Section] = &[Section::Orders, Section::Customers, Section::Products, Section::Content, Section::Design, Section::Settings];

    pub fn name(self) -> &'static str {
        match self {
            Section::Orders => "orders",
            Section::Customers => "customers",
            Section::Products => "products",
            Section::Content => "content",
            Section::Design => "design",
            Section::Settings => "settings",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Section::Orders => "Orders, order statuses, sales reports, the test cart",
            Section::Customers => "Customers, groups, price levels, coupons, reviews, callbacks",
            Section::Products => "Products, prices, stock, photos, brands, dictionaries, templates, marketplace feeds",
            Section::Content => "Pages, categories, blog, banners, filters, SEO, redirects",
            Section::Design => "Theme and CSS",
            Section::Settings => "Store settings, payment, delivery, currencies, languages, scripts, webhooks",
        }
    }
}

/// The section of a group of operations. A group without a section touches the whole
/// store, so a new group is closed until somebody thinks about it.
pub fn of_group(group: &str) -> &'static [Section] {
    match group {
        META | "setup" => &[],
        "orders" | "storefront" => &[Section::Orders],
        "customers" => &[Section::Customers],
        "catalog" | "products" | "dictionaries" | "templates" | "feeds" => &[Section::Products],
        "content" | "seo" => &[Section::Content],
        "design" => &[Section::Design],
        "settings" | "checkout" | "languages" | "webhooks" => &[Section::Settings],
        _ => Section::ALL,
    }
}

/// The level of every section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights([Level; Section::ALL.len()]);

impl Rights {
    pub const FULL: Rights = Rights::same(Level::Write);

    pub const fn same(level: Level) -> Rights {
        Rights([level; Section::ALL.len()])
    }

    /// `read`, `write`, `off`, or a level for the store and then the exceptions: `read,content:write`.
    pub fn parse(text: &str) -> Result<Rights> {
        let text = text.to_lowercase();
        let (mut rest, mut own) = (None, [None; Section::ALL.len()]);
        for word in text.split([',', ' ']).filter(|w| !w.is_empty()) {
            let (place, level) = match word.split_once(':') {
                Some((name, level)) => (&mut own[section(name)? as usize], level),
                None => (&mut rest, word),
            };
            if place.replace(Level::parse(level)?).is_some() {
                return Err(wrong(format!("«{word}» is the second level for the same place")));
            }
        }
        // A guess here would open or close a part of the store in silence.
        let rest = rest.ok_or_else(|| wrong("There is no level for the whole store").hint("It goes first: read,content:write"))?;
        Ok(Rights(own.map(|l| l.unwrap_or(rest))))
    }

    pub fn level(self, s: Section) -> Level {
        self.0[s as usize]
    }

    /// What a call may do when it touches these sections.
    pub fn over(self, sections: &[Section]) -> Level {
        sections.iter().map(|s| self.level(*s)).min().unwrap_or(Level::Write)
    }

    pub fn highest(self) -> Level {
        self.0.into_iter().max().unwrap_or(Level::Off)
    }

    /// True when every section has the same level.
    pub fn is_plain(self) -> bool {
        self == Rights::same(self.highest())
    }

    /// The level of most sections: the rest are exceptions.
    pub fn main(self) -> Level {
        let count = |l: Level| self.0.iter().filter(|x| **x == l).count();
        // With equal counts the lower level is the honest name.
        Level::ALL.into_iter().rev().max_by_key(|l| count(*l)).unwrap_or(Level::Off)
    }

    /// Both limits together.
    pub fn and(self, other: Rights) -> Rights {
        let mut out = self;
        out.0.iter_mut().zip(other.0).for_each(|(a, b)| *a = (*a).min(b));
        out
    }
}

impl fmt::Display for Rights {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let main = self.main();
        f.write_str(main.name())?;
        for s in Section::ALL.iter().filter(|s| self.level(**s) != main) {
            write!(f, ",{}:{}", s.name(), self.level(*s).name())?;
        }
        Ok(())
    }
}

fn section(name: &str) -> Result<Section> {
    if let Some(s) = Section::ALL.iter().find(|s| s.name() == name) {
        return Ok(*s);
    }
    let e = wrong(format!("There is no section «{name}»"));
    Err(match of_group(name) {
        [s] => e.hint(format!("It is a part of «{}»", s.name())),
        _ => e.hint(format!("Sections: {}", Section::ALL.iter().map(|s| s.name()).collect::<Vec<_>>().join(", "))),
    })
}

fn wrong(m: impl Into<String>) -> Error {
    Error::new(Kind::Config, format!("Access: {}", m.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;

    fn rights(text: &str) -> Rights {
        Rights::parse(text).unwrap()
    }

    #[test]
    fn a_rule_says_the_same_after_it_was_saved() {
        for (text, short) in [
            ("read", "read"),
            (" WRITE ", "write"),
            ("read, content:write", "read,content:write"),
            ("write orders:off customers:off", "write,orders:off,customers:off"),
            ("off,products:read,orders:off", "off,products:read"),
            ("write,orders:read,customers:read,products:read,content:read", "read,design:write,settings:write"),
        ] {
            assert_eq!(rights(text).to_string(), short);
            assert_eq!(rights(short), rights(text), "{text}");
        }
    }

    #[test]
    fn a_wrong_rule_is_an_error_and_never_a_guess() {
        for text in ["", "orders:read", "read,write", "readonly", "read,orders:maybe", "read,orders:off,orders:write", "read,order:off", "read,:write"] {
            assert!(Rights::parse(text).is_err(), "{text}");
        }
        let hint = |t: &str| Rights::parse(t).unwrap_err().hint.unwrap();
        assert!(hint("read,seo:write").contains("«content»"));
        assert!(hint("read,records:write").contains("orders, customers"));
    }

    #[test]
    fn the_lower_of_two_limits_wins_in_every_section() {
        let both = rights("write,orders:off").and(rights("read,design:write"));
        assert_eq!(both.to_string(), "read,orders:off,design:write");
    }

    #[test]
    fn every_group_of_operations_has_its_section() {
        // Only these reach any data, and each of their operations finds the section by itself.
        let general = ["records", "api"];
        for o in ops::all() {
            assert_eq!(of_group(o.group).len() > 1, general.contains(&o.group), "{}", o.name);
            assert!(!general.contains(&o.group) || o.reach.is_some(), "{} does not say what it touches", o.name);
        }
    }
}
