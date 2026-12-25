//! The operations. Each one is data: a name, a text, the parameters, a function.
//!
//! One list feeds everything: the tools of the MCP server, the search, the batch,
//! the command line and the documentation.

use crate::access::{self, Section};
use crate::admin::Admin;
use crate::error::Result;
use crate::hub::Hub;
use crate::output;
use crate::schema::{Args, DRY, Param, object_schema, signature};
use crate::store::Store;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::sync::Arc;

pub mod banners;
pub mod blog;
pub mod catalog;
pub mod checkout_option;
pub mod contacts;
pub mod coupons;
pub mod design;
pub mod dictionaries;
pub mod feeds;
pub mod filters;
pub mod images;
pub mod languages;
pub mod meta;
pub mod order_admin;
pub mod orders;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    /// Deletes data or changes many records at once.
    Destructive,
}

pub type Run = for<'a> fn(&'a Ctx, &'a Args) -> BoxFuture<'a, Result<Value>>;
/// The sections of the store that one call touches.
pub type Reach = fn(&Args) -> Result<&'static [Section]>;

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
    /// For an operation whose arguments decide what it touches, and not its group.
    pub reach: Option<Reach>,
}

/// For an operation that touches no data of the store.
pub fn no_section(_: &Args) -> Result<&'static [Section]> {
    Ok(&[])
}

/// What an operation can use.
pub struct Ctx {
    /// Only the operations of the group `meta` can run without a store.
    pub store: Option<Arc<Store>>,
    pub hub: Arc<Hub>,
    /// The caller named the fields of the answer.
    pub picked: bool,
}

impl Ctx {
    pub fn store(&self) -> &Store {
        self.store.as_ref().expect("the hub opens a store before every operation")
    }

    pub fn admin(&self) -> &Admin {
        &self.store().admin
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
            reach: None,
        }
    };
    ($access:ident $name:literal, $title:literal, $about:expr, $words:literal, [$($param:expr),* $(,)?], $run:path) => {
        $crate::ops::Op {
            name: $name,
            group: GROUP,
            title: $title,
            about: $about,
            access: $crate::ops::Access::$access,
            params: &[$($param),*],
            words: $words,
            run: |c, a| Box::pin($run(c, a)),
            reach: None,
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
    pub const fn reach(mut self, reach: Reach) -> Op {
        self.reach = Some(reach);
        self
    }

    /// The sections that a call with these arguments touches.
    pub fn sections(&self, a: &Args) -> Result<&'static [Section]> {
        self.reach.map_or_else(|| Ok(access::of_group(self.group)), |f| f(a))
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
