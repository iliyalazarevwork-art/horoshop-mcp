//! The reference of the operations as Markdown, for people who read Ukrainian. The texts of
//! the operations are English there too: they are what the model reads. A test keeps the file
//! equal to the code.

use crate::access::{Section, of_group};
use crate::ops::{self, Access, Op, uk};
use crate::schema::{Args, DRY, Param};
use std::fmt::Write;

/// A group, its title in the terminal and its title in the reference.
const GROUPS: &[(&str, &str, &str)] = &[
    ("meta", "Search and batch", "Пошук і виконання"),
    ("setup", "Stores and access", "Магазини й доступ"),
    ("orders", "Orders", "Замовлення"),
    ("catalog", "Catalog of the public API", "Каталог через публічний API"),
    ("customers", "Customers", "Покупці"),
    ("checkout", "Payment, delivery, currencies", "Оплата, доставка, валюти"),
    ("webhooks", "Webhooks", "Вебхуки"),
    ("storefront", "Storefront", "Тестовий кошик на вітрині"),
    ("settings", "Settings of the store", "Налаштування магазину"),
    ("seo", "SEO", "SEO"),
    ("design", "Design", "Дизайн"),
    ("records", "Any record of the admin panel", "Будь-який запис адмінки"),
    ("products", "Products in the admin panel", "Товари в адмінці"),
    ("feeds", "Marketplace feeds", "Фіди маркетплейсів"),
    ("api", "Direct calls", "Прямі запити"),
    ("dictionaries", "Dictionaries", "Довідники"),
    ("templates", "Product templates", "Шаблони товарів"),
    ("languages", "Languages", "Мови"),
    ("content", "Pages, categories, blog, banners, filters", "Сторінки, категорії, блог, банери, фільтри"),
];

pub fn title(group: &str) -> &str {
    GROUPS.iter().find(|(g, ..)| *g == group).map_or(group, |(_, t, _)| t)
}

pub fn operations() -> String {
    let mut s = String::from(
        "# Операції\n\n\
         Цей файл робить програма: `horoshop-mcp ops --markdown > docs/operations.md`.\n\n\
         Перед зміною сервер показує план. Змінює він лише з `dryRun: false`. Кожна операція приймає ще `store` (назва магазину), \
         `pick` (повернути лише ці поля) і `allowLarge` (без обмеження розміру відповіді).\n\n\
         Правило прав називає розділ групи (`orders:read`) або одну операцію (`admin_order_update:off`). \
         Те, що працює з будь-яким записом (список, виклик API, зображення, вебхук), підкоряється розділу цього запису. \
         Що дозволено кожній операції, показує `horoshop-mcp agents`.\n\n\
         Описи й параметри тут англійською: саме їх читає модель. Просити її можна українською.\n\n",
    );
    for (group, _, title) in GROUPS {
        let n = ops::all().filter(|o| o.group == *group).count();
        let _ = writeln!(s, "- [{title}](#{}): {n}", anchor(title));
    }
    for (group, _, title) in GROUPS {
        let _ = write!(s, "\n## {title}\n\nГрупа `{group}`.{}\n", access_of(of_group(group)));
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
    format!(" Розділ прав: {}.", names.join(", "))
}

fn anchor(title: &str) -> String {
    title.to_lowercase().replace(' ', "-").replace([',', '.'], "")
}

fn one(s: &mut String, op: &Op) {
    let access = match op.access {
        Access::Read => "Читає",
        Access::Write => "Змінює",
        Access::Destructive => "Змінює багато записів одразу або назавжди",
        Access::Delete => "Видаляє",
    };
    let own = op.sections(&Args::default()).ok().filter(|s| *s != of_group(op.group)).map(access_of).unwrap_or_default();
    let _ = write!(s, "\n### {}\n\n**{}.** {access}.{own}\n\n{}\n", op.name, uk::title(op.short()), op.about);
    let params: Vec<&Param> = op.params.iter().filter(|p| p.name != DRY.name).collect();
    if !params.is_empty() {
        s.push('\n');
    }
    for p in params {
        let about = if p.about.is_empty() { String::new() } else { format!(". {}", p.about) };
        let _ = writeln!(s, "- `{}`{}: `{}`{about}", p.name, if p.req { " (обовʼязково)" } else { "" }, p.ty.sign());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_is_equal_to_the_code() {
        for o in ops::all() {
            assert!(GROUPS.iter().any(|(g, ..)| *g == o.group), "the group {} has no title", o.group);
        }
        let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/operations.md")).unwrap_or_default();
        assert!(file == operations(), "docs/operations.md is old. Run: horoshop-mcp ops --markdown > docs/operations.md");
    }
}
