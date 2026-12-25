//! What an AI may do with a store.
//!
//! How much: a level is a set of three rights, to read, to change and to delete.
//! Where: the whole store, a section of it, one tool. The more exact place wins.
//! Who sets it: `agents.rs`. Several limits work together and the lowest one wins.

use crate::error::{Error, Kind, Result};
use crate::hub::META;
use crate::ops::{self, Access, Op};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level(u8);

impl Level {
    /// The data does not go to the model.
    pub const OFF: Level = Level(0);
    /// Reads, and the plan of a change.
    pub const READ: Level = Level(1);
    /// Changes, and does not see what is there. Also the right to change alone.
    pub const WRITE_ONLY: Level = Level(2);
    /// Reads and changes. Deletes nothing.
    pub const WRITE: Level = Level(3);
    /// Also deletes.
    pub const FULL: Level = Level(7);
    /// The right to delete alone. A rule has no word for it.
    pub const DELETE: Level = Level(4);

    /// The words of a rule, from the least to the most.
    pub const ALL: [(Level, &'static str); 5] =
        [(Level::OFF, "off"), (Level::READ, "read"), (Level::WRITE_ONLY, "write-only"), (Level::WRITE, "write"), (Level::FULL, "full")];

    pub fn name(self) -> &'static str {
        Level::ALL.iter().find(|(l, _)| *l == self).map_or("limited", |(_, n)| n)
    }

    pub fn parse(word: &str) -> Result<Level> {
        let found = Level::ALL.iter().find(|(_, n)| *n == word).map(|(l, _)| *l);
        found.ok_or_else(|| wrong(format!("«{word}» is not a level")).hint(format!("Levels: {}", Level::ALL.map(|(_, n)| n).join(", "))))
    }

    /// What the need of a call is in words: «may not change orders».
    pub fn verb(self) -> &'static str {
        match self {
            Level::READ => "read",
            Level::WRITE_ONLY => "change",
            Level::WRITE => "read and change",
            _ => "delete in",
        }
    }

    pub fn has(self, need: Level) -> bool {
        self.and(need) == need
    }

    pub fn and(self, other: Level) -> Level {
        Level(self.0 & other.0)
    }

    pub fn or(self, other: Level) -> Level {
        Level(self.0 | other.0)
    }

    fn without(self, other: Level) -> Level {
        Level(self.0 & !other.0)
    }
}

/// What a tool can do under a limit, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Closed,
    /// Shows what it would change.
    PlanOnly,
    /// Changes the store and tells nothing about it.
    Blind,
    Works,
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
    /// Each of them alone: what a tool for any record can touch.
    pub const EACH: &'static [&'static [Section]] =
        &[&[Section::Orders], &[Section::Customers], &[Section::Products], &[Section::Content], &[Section::Design], &[Section::Settings]];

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

/// One limit: the level of every section and the exceptions for tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rights {
    sections: [Level; Section::ALL.len()],
    /// A name without `horoshop_`, or a part of names with `*`.
    tools: Vec<(String, Level)>,
}

/// Where a word of a rule applies.
#[derive(Debug, PartialEq)]
enum Place {
    Store,
    Section(Section),
    Tool(String),
}

impl Rights {
    pub const FULL: Rights = Rights::same(Level::FULL);

    pub const fn same(level: Level) -> Rights {
        Rights { sections: [level; Section::ALL.len()], tools: Vec::new() }
    }

    /// A level for the store and then the exceptions: `read,content:write,admin_banner_create:off`.
    pub fn parse(text: &str) -> Result<Rights> {
        let words = words(text)?;
        // A guess here would open or close a part of the store in silence.
        if !words.iter().any(|(p, _)| *p == Place::Store) {
            return Err(wrong("There is no level for the whole store").hint("It goes first: read,content:write"));
        }
        Rights::same(Level::OFF).with(words)
    }

    /// The same, and without a level for the store it changes only the places that it names.
    /// `default` takes an exception of a tool away.
    pub fn change(&self, text: &str) -> Result<Rights> {
        self.clone().with(words(text)?)
    }

    fn with(mut self, words: Vec<(Place, Option<Level>)>) -> Result<Rights> {
        if let Some((_, Some(level))) = words.iter().find(|(p, _)| *p == Place::Store) {
            self = Rights::same(*level);
        }
        for (place, level) in words {
            match (place, level) {
                (Place::Store, _) => {}
                (Place::Section(s), Some(l)) => self.sections[s as usize] = l,
                (Place::Section(s), None) => return Err(wrong(format!("«default» is only for a tool. Say the level of {}", s.name()))),
                (Place::Tool(name), level) => {
                    self.tools.retain(|(n, _)| *n != name);
                    self.tools.extend(level.map(|l| (name, l)));
                }
            }
        }
        let open = self.sections.into_iter().fold(Level::OFF, Level::or);
        let useless = |(name, l): &&(String, Level)| ops::find(name).is_some_and(|o| o.works_with_any()) && !open.has(*l);
        if let Some((name, l)) = self.tools.iter().find(useless) {
            return Err(wrong(format!("{name} works with every section, so its own level only lowers. «{name}:{}» opens nothing", l.name()))
                .hint("Open the section: read,products:write"));
        }
        Ok(self)
    }

    pub fn level(&self, s: Section) -> Level {
        self.sections[s as usize]
    }

    pub fn tools(&self) -> &[(String, Level)] {
        &self.tools
    }

    /// The level that a person gave to this tool: by its name, or by a part of it.
    pub fn own(&self, op: &Op) -> Option<Level> {
        let name = op.short();
        let exact = self.tools.iter().find(|(n, _)| n == name).map(|(_, l)| *l);
        exact.or_else(|| self.tools.iter().filter(|(n, _)| n.contains('*') && fits(n, name)).map(|(_, l)| *l).reduce(Level::and))
    }

    /// What this tool may do when it touches these sections.
    pub fn of(&self, op: &Op, sections: &[Section]) -> Level {
        let open = |level: fn(&Rights, Section) -> Level| sections.iter().map(|s| level(self, *s)).fold(Level::FULL, Level::and);
        if op.works_with_any() {
            // It can do the work of the other tools, so their exceptions limit it too.
            return self.own(op).unwrap_or(Level::FULL).and(open(Rights::strict));
        }
        self.own(op).unwrap_or_else(|| open(|r, s| r.level(s)))
    }

    /// The level of a section without the work that is closed for one of its tools.
    fn strict(&self, s: Section) -> Level {
        self.closing(s).fold(self.level(s), |level, (_, closed)| level.without(closed))
    }

    /// The tools of a section that lost their right, and the right.
    fn closing(&self, s: Section) -> impl Iterator<Item = (&'static Op, Level)> {
        let own = |o: &'static Op| Some((o, o.access.right().without(self.own(o)?)));
        let all = if self.tools.is_empty() { None } else { Some(ops::all()) };
        all.into_iter().flatten().filter(move |o| !o.works_with_any() && o.always().contains(&s)).filter_map(own).filter(|(_, l)| *l != Level::OFF)
    }

    /// The most that this tool can do with some arguments.
    pub fn state(&self, op: &Op) -> State {
        if op.starts_others() {
            let changes = self.best(|o| o.access != Access::Read);
            return match self.own(op).unwrap_or(Level::FULL) {
                l if l.has(Level::WRITE_ONLY) && changes > State::PlanOnly => changes,
                l if l.has(Level::READ) && !self.is_off() => State::PlanOnly,
                _ => State::Closed,
            };
        }
        let level = |r: Level| op.reaches().iter().any(|s| self.of(op, s).has(r));
        match op.access.right() {
            Level::READ if level(Level::READ) => State::Works,
            Level::READ => State::Closed,
            right if level(right.or(Level::READ)) => State::Works,
            right if level(right) => State::Blind,
            _ if level(Level::READ) && op.has_plan() => State::PlanOnly,
            _ => State::Closed,
        }
    }

    /// The most that one of these tools can do with the data of the store.
    fn best(&self, which: fn(&Op) -> bool) -> State {
        let with_data = ops::all().filter(|o| which(o) && !o.starts_others() && !o.reaches().concat().is_empty());
        with_data.map(|o| self.state(o)).max().unwrap_or(State::Closed)
    }

    pub fn is_off(&self) -> bool {
        self.best(|_| true) == State::Closed
    }

    /// True when the whole store has one level.
    pub fn is_plain(&self) -> bool {
        *self == Rights::same(self.sections[0])
    }

    /// The level of most sections: the rest are exceptions.
    pub fn main(&self) -> Level {
        let count = |l: Level| self.sections.iter().filter(|x| **x == l).count();
        // With equal counts the lower level is the honest name.
        Level::ALL.into_iter().rev().map(|(l, _)| l).max_by_key(|l| count(*l)).unwrap_or(Level::OFF)
    }

    /// Both limits together.
    pub fn and(&self, other: &Rights) -> Rights {
        if self.is_plain() && !other.is_plain() {
            return other.and(self);
        }
        let mut out = self.clone();
        out.sections.iter_mut().zip(other.sections).for_each(|(a, b)| *a = a.and(b));
        if other.is_plain() {
            out.tools.iter_mut().for_each(|(_, l)| *l = l.and(other.sections[0]));
            return out;
        }
        out.tools.clear();
        for op in ops::all().filter(|o| self.own(o).or(other.own(o)).is_some()) {
            out.tools.push((op.short().into(), self.alone(op).and(other.alone(op))));
        }
        out
    }

    /// The level of a tool without the exceptions of the others, and only the rights that it uses.
    fn alone(&self, op: &Op) -> Level {
        let level = if op.works_with_any() { self.own(op).unwrap_or(Level::FULL) } else { self.of(op, op.always()) };
        level.and(op.uses())
    }

    /// True when this limit opens nothing that the other one closes.
    pub fn within(&self, other: &Rights) -> bool {
        self.sections.iter().zip(other.sections).all(|(mine, their)| their.has(*mine)) && ops::all().all(|o| other.alone(o).has(self.alone(o)))
    }

    /// Why this tool may not do it: what is closed, in words.
    pub fn why(&self, op: &Op, sections: &[Section], need: Level) -> String {
        let closed = |level: fn(&Rights, Section) -> Level| sections.iter().copied().filter(|s| !level(self, *s).has(need)).collect::<Vec<_>>();
        let names = |l: &[Section]| l.iter().map(|s| s.name()).collect::<Vec<_>>().join(", ");
        if self.own(op).is_some_and(|l| !l.has(need)) {
            let what = if need == Level::READ { "use" } else { "make changes with" };
            return format!("may not {what} {}", op.name);
        }
        let plain = closed(|r, s| r.level(s));
        if !plain.is_empty() {
            return format!("may not {} {}", need.verb(), names(&plain));
        }
        let hidden = closed(Rights::strict);
        let same = hidden.iter().flat_map(|s| self.closing(*s)).find(|(_, l)| need.and(*l) != Level::OFF).map_or("", |(o, _)| o.name);
        format!("may not {} {} with {}: {same} is limited, and this tool could do the same", need.verb(), names(&hidden), op.name)
    }
}

impl fmt::Display for Rights {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let main = self.main();
        f.write_str(main.name())?;
        for s in Section::ALL.iter().filter(|s| self.level(**s) != main) {
            write!(f, ",{}:{}", s.name(), self.level(*s).name())?;
        }
        self.tools.iter().try_for_each(|(name, l)| write!(f, ",{name}:{}", l.name()))
    }
}

/// The words of a rule. The level `default` is None.
fn words(text: &str) -> Result<Vec<(Place, Option<Level>)>> {
    let mut out: Vec<(Place, Option<Level>)> = Vec::new();
    for word in text.to_lowercase().split([',', ' ', '\n']).filter(|w| !w.is_empty()) {
        let (place, level) = match word.split_once(':') {
            Some((name, "default")) => (place(name)?, None),
            Some((name, level)) => (place(name)?, Some(Level::parse(level)?)),
            None => (Place::Store, Some(Level::parse(word)?)),
        };
        if out.iter().any(|(p, _)| *p == place) {
            return Err(wrong(format!("«{word}» is the second level for the same place")));
        }
        out.push((place, level));
    }
    Ok(out)
}

fn place(name: &str) -> Result<Place> {
    if let Some(s) = Section::ALL.iter().find(|s| s.name() == name) {
        return Ok(Place::Section(*s));
    }
    if name.contains('*') {
        let mask = name.strip_prefix("horoshop_").unwrap_or(name);
        if ops::all().any(|o| fits(mask, o.short())) {
            return Ok(Place::Tool(mask.into()));
        }
        return Err(wrong(format!("No tool has a name like «{name}»")).hint("horoshop-mcp ops"));
    }
    if let Some(op) = ops::find(name).filter(|_| !name.is_empty()) {
        return Ok(Place::Tool(op.short().into()));
    }
    let e = wrong(format!("There is no section and no tool «{name}»"));
    Err(match of_group(name) {
        [s] => e.hint(format!("It is a part of «{}»", s.name())),
        _ => e.hint(format!("Sections: {}. Tools: horoshop-mcp ops", Section::ALL.iter().map(|s| s.name()).collect::<Vec<_>>().join(", "))),
    })
}

/// `admin_banner_*` and `*_delete`: a star is any text.
fn fits(mask: &str, name: &str) -> bool {
    let parts: Vec<&str> = mask.split('*').collect();
    let [first, middle @ .., last] = parts.as_slice() else { return mask == name };
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    for part in middle {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

fn wrong(m: impl Into<String>) -> Error {
    Error::new(Kind::Config, format!("Access: {}", m.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rights(text: &str) -> Rights {
        Rights::parse(text).unwrap()
    }

    #[test]
    fn a_rule_says_the_same_after_it_was_saved() {
        for (text, short) in [
            ("read", "read"),
            (" WRITE ", "write"),
            ("read, content:write", "read,content:write"),
            ("full orders:off customers:off", "full,orders:off,customers:off"),
            ("off,products:read,orders:off", "off,products:read"),
            ("full,orders:read,customers:read,products:read,content:read", "read,design:full,settings:full"),
            ("write,orders:write-only", "write,orders:write-only"),
            ("read,horoshop_admin_banner_create:write", "read,admin_banner_create:write"),
            ("write,horoshop_admin_blog_*:off,*_delete:read", "write,admin_blog_*:off,*_delete:read"),
        ] {
            assert_eq!(rights(text).to_string(), short);
            assert_eq!(rights(short), rights(text), "{text}");
        }
    }

    #[test]
    fn a_wrong_rule_is_an_error_and_never_a_guess() {
        for text in [
            "",
            "orders:read",
            "read,write",
            "readonly",
            "read,orders:maybe",
            "read,orders:off,orders:write",
            "read,order:off",
            "read,:write",
            "read,orders:default",
            "read,nothing_*:off",
            "read,admin_order_updat:off",
            "read,orders_get:off,horoshop_orders_get:read",
        ] {
            assert!(Rights::parse(text).is_err(), "{text}");
        }
        let hint = |t: &str| Rights::parse(t).unwrap_err().hint.unwrap();
        assert!(hint("read,seo:write").contains("«content»"));
        assert!(hint("read,records:write").contains("orders, customers"));
        assert!(hint("read,orders:maybe").contains("write-only"));
        // It changes any record, so the sections decide and this word would open nothing.
        assert!(hint("read,admin_record_save:write").contains("Open the section"));
        assert!(Rights::parse("read,products:write,admin_record_save:write").is_ok());
    }

    #[test]
    fn a_rule_without_the_first_level_changes_only_what_it_names() {
        let now = rights("read,content:write,admin_banner_create:off");
        let change = |text: &str| now.change(text).unwrap().to_string();
        assert_eq!(change("orders:off"), "read,orders:off,content:write,admin_banner_create:off");
        assert_eq!(change("admin_order_update:write"), "read,content:write,admin_banner_create:off,admin_order_update:write");
        assert_eq!(change("admin_banner_create:default"), "read,content:write");
        assert_eq!(change("write"), "write", "a whole rule replaces the old one");
    }

    #[test]
    fn the_more_exact_place_wins() {
        let r = rights("off,content:read,admin_blog_*:off,admin_blog_post_create:write");
        let state = |name: &str| r.state(ops::find(name).unwrap());
        assert_eq!(state("admin_blog_post_create"), State::Works, "the tool is stronger than the mask");
        assert_eq!(state("admin_blog_post_update"), State::Closed, "the mask is stronger than the section");
        assert_eq!((state("admin_page_create"), state("admin_page_get")), (State::PlanOnly, State::Works));
        assert_eq!(state("orders_get"), State::Closed, "the store");
        // Two masks for one tool: the lower level.
        assert_eq!(rights("full,admin_*:read,*_delete:off").state(ops::find("admin_order_delete").unwrap()), State::Closed);
    }

    #[test]
    fn a_star_is_any_text() {
        for (mask, name, yes) in [
            ("*_delete", "admin_order_delete", true),
            ("admin_*_delete", "admin_order_delete", true),
            ("admin_banner_*", "admin_banner_create", true),
            ("*order*", "admin_order_get", true),
            ("*", "auth", true),
            ("*_delete", "admin_order_deleted", false),
            ("order_*", "admin_order_get", false),
            ("a*a", "a", false),
        ] {
            assert_eq!(fits(mask, name), yes, "{mask} {name}");
        }
    }

    #[test]
    fn the_lower_of_two_limits_wins_in_every_place() {
        let both = |a: &str, b: &str| rights(a).and(&rights(b)).to_string();
        assert_eq!(both("write,orders:off", "read,design:write"), "read,orders:off,design:write");
        assert_eq!(both("full", "read,admin_order_update:write"), "read,admin_order_update:write");
        assert_eq!(both("read", "off,admin_blog_*:write"), "off,admin_blog_*:read");
        assert_eq!(both("full,orders:read", "read,admin_order_update:write"), "read,admin_order_update:read");
        assert_eq!(both("write,orders:write-only", "read"), "read,orders:off");
    }

    #[test]
    fn more_rights_are_never_taken_for_less() {
        for (new, old, less) in [
            ("read", "write", true),
            ("write", "read", false),
            ("write-only", "read", false),
            ("full,orders:off", "full", true),
            ("read,admin_order_update:write", "read", false),
            ("read,admin_order_update:write", "read,orders:write", true),
            ("full", "full,batch:read", false),
            ("full,*_delete:off", "full", true),
        ] {
            assert_eq!(rights(new).within(&rights(old)), less, "{old} → {new}");
        }
    }

    #[test]
    fn every_group_of_operations_has_its_section() {
        // Only these reach any data, and each of their operations finds the section by itself.
        let general = ["records", "api"];
        for o in ops::all() {
            assert_eq!(of_group(o.group).len() > 1, general.contains(&o.group), "{}", o.name);
            assert!(!general.contains(&o.group) || !matches!(o.reach, ops::Reach::Group), "{} does not say what it touches", o.name);
        }
    }

    #[test]
    fn what_deletes_says_it_with_its_level() {
        let deletes = |name: &str| ["_delete", "_remove", "_unsubscribe"].iter().any(|end| name.ends_with(end));
        for o in ops::all().filter(|o| deletes(o.name) && o.name != "horoshop_cart_remove") {
            assert_eq!(o.access, Access::Delete, "{}", o.name);
        }
    }
}
