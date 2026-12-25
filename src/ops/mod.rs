//! The operations. Each one is data: a name, a text, the parameters, a function.
//!
//! One list feeds everything: the tools of the MCP server, the search, the batch,
//! the command line and the documentation.

use crate::access::{self, Level, Section};
use crate::admin::Admin;
use crate::error::Result;
use crate::hub::{Hub, META};
use crate::output;
use crate::schema::{Args, DRY, Param, object_schema, signature};
use crate::store::Store;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::sync::Arc;

pub mod banners;
pub mod blocks;
pub mod blog;
pub mod catalog;
pub mod checkout_option;
pub mod contacts;
pub mod coupons;
pub mod design;
pub mod dictionaries;
pub mod feeds;
pub mod filters;
pub mod gallery;
pub mod images;
pub mod languages;
pub mod meta;
pub mod options;
pub mod order_admin;
pub mod orders;
pub mod overlay;
pub mod pages;
pub mod price_import;
pub mod products;
pub mod records;
pub mod redirects;
pub mod search;
pub mod seo;
pub mod settings;
pub mod setup;
pub mod shop;
pub mod storefront;
pub mod templates;
pub mod texts;
pub mod tracking;
pub mod uk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    /// Changes many records at once, or nobody can take it back.
    Destructive,
    /// Removes records forever.
    Delete,
}

impl Access {
    pub fn right(self) -> Level {
        match self {
            Access::Read => Level::READ,
            Access::Write | Access::Destructive => Level::WRITE_ONLY,
            Access::Delete => Level::DELETE,
        }
    }
}

pub type Run = for<'a> fn(&'a Ctx, &'a Args) -> BoxFuture<'a, Result<Value>>;

/// The sections of the store that a call touches.
pub enum Reach {
    /// The section of the group.
    Group,
    /// Always the same ones.
    Fixed(&'static [Section]),
    /// The arguments decide. The list has every answer that is possible.
    ByArgs(fn(&Args) -> Result<&'static [Section]>, &'static [&'static [Section]]),
}

pub struct Op {
    pub name: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    /// What the model needs to know before the call. Not a manual.
    pub about: &'static str,
    pub access: Access,
    pub params: &'static [Param],
    /// Words of people for the search, in Ukrainian and Russian.
    pub words: &'static str,
    pub run: Run,
    pub reach: Reach,
    /// The right that a real run needs, when the arguments decide it and not `access`.
    pub need: Option<Need>,
}

pub struct Need {
    of: fn(&Args) -> Level,
    /// The most that a call can need.
    most: Level,
}

/// What an operation can use.
pub struct Ctx {
    /// Only the operations of the group `meta` can run without a store.
    pub store: Option<Arc<Store>>,
    pub hub: Arc<Hub>,
    /// The caller named the fields of the answer.
    pub picked: bool,
    /// The operation that runs. Another one that it starts gets no more than its own rule gives.
    pub op: &'static Op,
    /// What this call may do.
    pub level: Level,
}

impl Ctx {
    pub fn store(&self) -> &Store {
        self.store.as_ref().expect("the hub opens a store before every operation")
    }

    pub fn admin(&self) -> &Admin {
        &self.store().admin
    }

    /// Asks for one more right, when only the content of a call shows that it needs it.
    pub fn may(&self, need: Level, what: &str) -> Result<()> {
        if self.level.has(need) { Ok(()) } else { Err(self.hub.refusal(self.op, &self.store().name, need, what)) }
    }

    /// Takes the empty fields out of the records: a third of a product says nothing.
    /// When the caller named the fields, an empty one is an answer too.
    pub fn lean(&self, records: &mut [Value]) {
        if !self.picked {
            records.iter_mut().for_each(output::drop_empty);
        }
    }

    /// Calls a function of the public API and gives its `response`.
    pub async fn api(&self, func: &str, params: Value) -> Result<Value> {
        self.store().api.call(func, params).await.map(|r| r.response)
    }
}

/// Sends the arguments to a function of the public API as they are.
pub async fn forward(c: &Ctx, a: &Args, func: &str) -> Result<Value> {
    let mut p = a.0.clone();
    p.remove("dryRun");
    c.api(func, Value::Object(p)).await
}

/// Declares one operation of a module. The module has a constant `GROUP`.
/// The last part is a function, or the name of a public API function in quotes.
#[macro_export]
macro_rules! op {
    ($access:ident $name:literal, $title:literal, $about:expr, $words:literal, [$($param:expr),* $(,)?], $func:literal) => {
        $crate::ops::Op {
            name: $name,
            group: GROUP,
            title: $title,
            about: $about,
            access: $crate::ops::Access::$access,
            params: &[$($param),*],
            words: $words,
            run: |c, a| Box::pin($crate::ops::forward(c, a, $func)),
            reach: $crate::ops::Reach::Group,
            need: None,
        }
    };
    ($access:ident $name:literal, $title:literal, $about:expr, $words:literal, [$($param:expr),* $(,)?], $run:path) => {
        $crate::op!($access $name, $title, $about, $words, {[$($param),*]}, $run)
    };
    ($access:ident $name:literal, $title:literal, $about:expr, $words:literal, $params:expr, $run:path) => {
        $crate::ops::Op {
            name: $name,
            group: GROUP,
            title: $title,
            about: $about,
            access: $crate::ops::Access::$access,
            params: &$params,
            words: $words,
            run: |c, a| Box::pin($run(c, a)),
            reach: $crate::ops::Reach::Group,
            need: None,
        }
    };
}

/// Every module with operations. The order here is the order of the tools.
const MODULES: &[&[Op]] = &[
    meta::OPS,
    setup::OPS,
    orders::OPS,
    order_admin::OPS,
    catalog::OPS,
    shop::OPS,
    storefront::OPS,
    shop::checkout::OPS,
    shop::hooks::OPS,
    checkout_option::OPS,
    coupons::OPS,
    settings::OPS,
    contacts::OPS,
    tracking::OPS,
    settings::seo::OPS,
    seo::OPS,
    redirects::OPS,
    design::OPS,
    options::OPS,
    blocks::OPS,
    gallery::OPS,
    records::OPS,
    products::OPS,
    price_import::OPS,
    feeds::OPS,
    setup::direct::OPS,
    dictionaries::OPS,
    templates::OPS,
    languages::OPS,
    pages::OPS,
    blog::OPS,
    banners::OPS,
    filters::OPS,
    images::OPS,
];

pub fn all() -> impl Iterator<Item = &'static Op> {
    MODULES.iter().flat_map(|m| m.iter())
}

/// Finds an operation by its full name or without the prefix.
pub fn find(name: &str) -> Option<&'static Op> {
    let n = name.trim().to_ascii_lowercase().replace(['-', '.', '/'], "_");
    all()
        .find(|o| o.name == n)
        .or_else(|| all().find(|o| o.name.strip_prefix("horoshop_") == Some(&n)))
        .or_else(|| all().find(|o| o.name.strip_prefix("horoshop_admin_") == Some(&n)))
}

impl Op {
    pub const fn touches(mut self, sections: &'static [Section]) -> Op {
        self.reach = Reach::Fixed(sections);
        self
    }

    pub const fn reach(mut self, by: fn(&Args) -> Result<&'static [Section]>, all: &'static [&'static [Section]]) -> Op {
        self.reach = Reach::ByArgs(by, all);
        self
    }

    pub const fn need(mut self, of: fn(&Args) -> Level, most: Level) -> Op {
        self.need = Some(Need { of, most });
        self
    }

    /// The name as a person writes it in a rule.
    pub fn short(&self) -> &'static str {
        self.name.strip_prefix("horoshop_").unwrap_or(self.name)
    }

    /// The sections that a call with these arguments touches.
    pub fn sections(&self, a: &Args) -> Result<&'static [Section]> {
        match self.reach {
            Reach::ByArgs(by, _) => by(a),
            _ => Ok(self.always()),
        }
    }

    /// The sections that every call touches. Empty when the arguments decide.
    pub fn always(&self) -> &'static [Section] {
        match self.reach {
            Reach::Group => access::of_group(self.group),
            Reach::Fixed(sections) => sections,
            Reach::ByArgs(..) => &[],
        }
    }

    /// Every list of sections that a call can touch.
    pub fn reaches(&self) -> Vec<&'static [Section]> {
        match self.reach {
            Reach::ByArgs(_, all) => all.to_vec(),
            _ => vec![self.always()],
        }
    }

    /// True for a tool that can do the work of other tools: any record, any function, any operation.
    pub fn works_with_any(&self) -> bool {
        matches!(self.reach, Reach::ByArgs(..)) || self.starts_others()
    }

    /// The call and the batch. Every operation that they start has a check of its own.
    pub fn starts_others(&self) -> bool {
        self.group == META && self.access != Access::Read
    }

    /// The right that this call needs. The plan of a change only reads.
    pub fn needs(&self, a: &Args) -> Level {
        if self.access == Access::Read || (self.has_dry_run() && a.dry()) {
            return Level::READ;
        }
        self.need.as_ref().map_or(self.access.right(), |n| (n.of)(a))
    }

    /// Every right that some call of this tool needs. More than that gives it nothing.
    pub fn uses(&self) -> Level {
        let most = if self.starts_others() { Level::FULL } else { self.need.as_ref().map_or(self.access.right(), |n| n.most) };
        most.or(Level::READ)
    }

    /// True when it shows a plan before the change. The call and the batch pass the plans of others on.
    pub fn has_plan(&self) -> bool {
        self.has_dry_run() || self.group == META
    }

    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == name)
    }

    pub fn has_dry_run(&self) -> bool {
        self.param("dryRun").is_some()
    }

    /// False for an operation whose own `dryRun` text says that it is off unless asked.
    pub fn dry_by_default(&self) -> bool {
        self.param("dryRun").is_some_and(|p| p.about == DRY.about)
    }

    /// `horoshop_orders_get(from?: string, limit?: int)`
    pub fn signature(&self) -> String {
        format!("{}({})", self.name, signature(self.params))
    }

    /// The JSON schema of the arguments. `stores` is the list of names when there are several.
    pub fn schema(&self, stores: &[&str]) -> Value {
        let mut s = object_schema(self.params);
        if !stores.is_empty() {
            s["properties"]["store"] = json!({ "type": "string", "enum": stores });
        }
        if self.access == Access::Read && self.param("pick").is_none() {
            s["properties"]["pick"] =
                json!({ "type": "array", "items": { "type": "string" }, "description": "Return only these fields, e.g. [\"orders.order_id\"]" });
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_every_text_is_there() {
        let mut seen = HashSet::new();
        for o in all() {
            assert!(seen.insert(o.name), "{} is there two times", o.name);
            assert!(o.name.starts_with("horoshop_") && o.name.len() <= 64, "{}", o.name);
            assert!(!o.title.is_empty() && o.about.len() > 20 && !o.words.is_empty(), "{} has no text", o.name);
            let mut names = HashSet::new();
            assert!(o.params.iter().all(|p| names.insert(p.name)), "{} has a parameter two times", o.name);
        }
    }

    #[test]
    fn an_operation_that_reads_has_no_dry_run() {
        for o in all().filter(|o| o.access == Access::Read) {
            assert!(!o.has_dry_run(), "{}", o.name);
        }
    }

    #[test]
    fn short_names_work() {
        for n in ["horoshop_orders_get", "orders_get", "Orders-Get"] {
            assert_eq!(find(n).unwrap().name, "horoshop_orders_get");
        }
        assert!(find("nothing").is_none());
    }
}
