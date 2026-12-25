//! The reference of the operations as Markdown. A test keeps the file equal to the code.

use crate::access::{Section, of_group};
use crate::ops::{self, Access, Op};
use crate::schema::{Args, DRY, Param};
use std::fmt::Write;

const GROUPS: &[(&str, &str)] = &[
    ("meta", "Search and batch"),
    ("setup", "Stores and access"),
    ("orders", "Orders"),
    ("catalog", "Catalog of the public API"),
    ("customers", "Customers"),
    ("checkout", "Cart, delivery and payment"),
    ("webhooks", "Webhooks"),
    ("storefront", "Storefront"),
    ("settings", "Settings of the store"),
    ("seo", "SEO"),
    ("design", "Design"),
    ("records", "Any record of the admin panel"),
    ("products", "Products in the admin panel"),
    ("feeds", "Marketplace feeds"),
    ("api", "Direct calls"),
    ("dictionaries", "Dictionaries"),
    ("templates", "Product templates"),
    ("languages", "Languages"),
    ("content", "Pages, categories, blog, banners, filters"),
];

pub fn title(group: &str) -> &str {
    GROUPS.iter().find(|(g, _)| *g == group).map_or(group, |(_, t)| t)
}

pub fn operations() -> String {
    let mut s = String::from(
        "# Operations\n\n\
         The program makes this file: `horoshop-mcp ops --markdown > docs/operations.md`.\n\n\
         A write shows the plan first. `dryRun: false` does it. Every operation also accepts `store` (the name of the store), \
         `pick` (return only these fields) and `allowLarge` (no limit of the size).\n\n\
         A rule of the rights names the section of a group (`orders:read`) or one operation (`admin_order_update:off`). \
         What works with any record (a list, a call of the API, a picture, a webhook) follows the section of that record. \
         `horoshop-mcp agents` shows what each operation may do.\n\n",
    );
    for (group, title) in GROUPS {
        let n = ops::all().filter(|o| o.group == *group).count();
        let _ = writeln!(s, "- [{title}](#{}): {n}", anchor(title));
    }
    for (group, title) in GROUPS {
        let _ = write!(s, "\n## {title}\n\nGroup `{group}`.{}\n", access_of(of_group(group)));
        for op in ops::all().filter(|o| o.group == *group) {
            one(&mut s, op);
        }
    }
    s
}

/// Nothing for a call without data of the store and for one that works with any record.
fn access_of(sections: &[Section]) -> String {
    if sections.is_empty() || sections.len() == Section::ALL.len() {
        return String::new();
    }
    let names: Vec<String> = sections.iter().map(|s| format!("`{}`", s.name())).collect();
    format!(" Access: {}.", names.join(", "))
}

fn anchor(title: &str) -> String {
    title.to_lowercase().replace(' ', "-").replace([',', '.'], "")
}

fn one(s: &mut String, op: &Op) {
    let access = match op.access {
        Access::Read => "Reads",
        Access::Write => "Changes",
        Access::Destructive => "Changes many records, or for good",
        Access::Delete => "Deletes",
    };
    let own = op.sections(&Args::default()).ok().filter(|s| *s != of_group(op.group)).map(access_of).unwrap_or_default();
    let _ = write!(s, "\n### {}\n\n*{access}.* {}{own}\n", op.name, op.about);
    let params: Vec<&Param> = op.params.iter().filter(|p| p.name != DRY.name).collect();
    if !params.is_empty() {
        s.push('\n');
    }
    for p in params {
        let about = if p.about.is_empty() { String::new() } else { format!(". {}", p.about) };
        let _ = writeln!(s, "- `{}`{}: `{}`{about}", p.name, if p.req { " (required)" } else { "" }, p.ty.sign());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_is_equal_to_the_code() {
        for o in ops::all() {
            assert!(GROUPS.iter().any(|(g, _)| *g == o.group), "the group {} has no title", o.group);
        }
        let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/operations.md")).unwrap_or_default();
        assert!(file == operations(), "docs/operations.md is old. Run: horoshop-mcp ops --markdown > docs/operations.md");
    }
}
