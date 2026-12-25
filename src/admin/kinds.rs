//! What the admin panel can hold: one line for each kind of record.
//!
//! A kind has a number («handler») and a table. The number and the table open the
//! list, the editor and the save of any record in the same way.

use super::edit::Target;
use super::session::Admin;
use crate::error::{Error, Kind as ErrorKind, Result, bad_args};
use crate::memo::DAY;
use crate::net::Req;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    /// `edit.php` and `save.php`.
    Form,
    /// One record for the whole store, on a page of its own.
    Single(&'static str),
    /// Another operation has the editor.
    Other(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delete {
    List,
    /// Pages of the tree, one by one.
    Tree,
    /// Order statuses have orders behind them.
    Status,
    No(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct Kind {
    pub handler: u32,
    pub table: &'static str,
    pub slug: &'static str,
    pub title: &'static str,
    pub editor: Editor,
    pub delete: Delete,
    /// The number differs between stores: the menu of the store has the real one.
    pub menu: Option<&'static str>,
    /// The form shows these fields with a wrong value, so a save must not send them.
    pub hold: &'static [&'static str],
}

const fn k(handler: u32, table: &'static str, slug: &'static str, title: &'static str) -> Kind {
    Kind { handler, table, slug, title, editor: Editor::Form, delete: Delete::List, menu: None, hold: &[] }
}

pub const PAGES: u32 = 4;
pub const BLOG: u32 = 172;
pub const PRODUCTS: u32 = 17;
pub const ORDERS: u32 = 443;

const USE_SETTINGS: Delete = Delete::No("The store has one record of settings, it cannot be deleted");

pub const ALL: &[Kind] = &[
    Kind { delete: Delete::Tree, ..k(PAGES, "pages", "pages", "Сторінки й категорії") },
    Kind { hold: &["names[presence]", "names[countdown_end_time]"], ..k(PRODUCTS, "h_products", "products", "Товари") },
    // The form shows the first rubric, not the rubric of the article.
    Kind { hold: &["names[parent]"], ..k(BLOG, "h_news", "blog_posts", "Статті блогу й новини") },
    Kind {
        editor: Editor::Other("horoshop_admin_order_get and horoshop_admin_order_update"),
        delete: Delete::No("Use horoshop_admin_order_delete"),
        ..k(ORDERS, "h_carts", "orders", "Замовлення")
    },
    k(32, "h_users", "customers", "Клієнти"),
    k(259, "h_discount_card", "client_cards", "Картки клієнтів"),
    k(229, "h_comments", "reviews", "Відгуки й коментарі"),
    k(244, "h_call_me", "callbacks", "Зворотний дзвінок"),
    k(278, "h_favorites", "back_in_stock", "Повідомити про наявність"),
    k(263, "h_coupon", "coupons", "Сертифікати й купони"),
    k(264, "h_discount_card_settings", "cumulative_discounts", "Накопичувальні знижки"),
    k(234, "h_payment_type", "payment_methods", "Способи оплати"),
    k(235, "h_delivery", "delivery_methods", "Способи доставки"),
    k(262, "h_currency", "currencies", "Валюти"),
    k(341, "h_currency_rates", "currency_rates", "Курси валют"),
    k(439, "h_price_levels", "price_levels", "Типи цін"),
    k(440, "h_customer_groups", "customer_groups", "Групи покупців"),
    Kind { delete: Delete::Status, ..k(436, "h_order_statuses", "order_statuses", "Статуси замовлень") },
    k(349, "h_brands", "brands", "Бренди"),
    k(346, "h_colors", "colors", "Кольори"),
    k(351, "h_colors_simple", "filter_colors", "Кольори фільтра"),
    k(373, "h_icons", "stickers", "Стікери товарів"),
    k(293, "h_hints", "attribute_tooltips", "Підказки до характеристик"),
    k(428, "h_conditions", "product_conditions", "Стан товару"),
    k(321, "h_residues", "stock_residues", "Залишки на складах"),
    k(454, "h_suppliers", "suppliers", "Постачальники"),
    k(394, "h_banners_improved", "banners", "Банери"),
    k(378, "h_benefits", "benefits", "Переваги магазину"),
    k(380, "h_socials", "social_networks", "Соцмережі"),
    k(364, "h_presets", "filter_presets", "Пресети фільтрів (SEO)"),
    k(422, "h_indexed_filters", "indexed_filters", "Індексовані фільтри"),
    k(391, "h_seo_handlers", "seo_templates", "Шаблони SEO"),
    k(340, "l10n", "interface_translation", "Переклад інтерфейсу"),
    k(363, "h_sms_templates", "sms_templates", "Шаблони SMS"),
    k(261, "h_export_files", "export_templates", "Шаблони експорту"),
    k(429, "h_marketplace_templates", "marketplaces", "Маркетплейси"),
    k(427, "h_marketplaces_presence_settings", "marketplace_availability", "Наявність для маркетплейсів"),
    k(407, "h_marketing_system", "marketing_services", "Маркетингові сервіси"),
    k(425, "h_validation_files", "external_service_files", "Файли для зовнішніх сервісів"),
    k(412, "h_hook_subscriber", "webhook_subscribers", "Вебхуки"),
    k(387, "h_np_senders", "novapost_senders", "Нова пошта: відправники"),
    k(441, "h_np_contact_persons", "novapost_contacts", "Нова пошта: контактні особи"),
    k(438, "h_installments_payment", "installment_terms", "Оплата частинами: терміни"),
    k(447, "h_monobank_installments_payment", "monobank_installment_terms", "monobank: покупка частинами"),
    k(449, "h_checkbox_taxes", "checkbox_taxes", "Checkbox: податкові ставки"),
    Kind {
        menu: Some("settings_vchasno_payment_types"), ..k(458, "h_vchasno_payment_types", "vchasno_payment", "Вчасно.Каса: способи оплати")
    },
    k(7, "admins", "admins", "Користувачі адмінки"),
    Kind {
        editor: Editor::Single("/adminLegacy/utils/site_settings.php"),
        delete: USE_SETTINGS,
        ..k(PAGES, "pages", "site_settings", "Загальні налаштування магазину")
    },
    Kind {
        editor: Editor::Single("/adminLegacy/utils/payment_settings.php"),
        delete: USE_SETTINGS,
        ..k(437, "h_payment_integration_settings_extra", "payment_settings", "Налаштування платіжних систем")
    },
    Kind {
        editor: Editor::Other("horoshop_admin_template_schema and horoshop_admin_product_template_get"),
        delete: Delete::No("Delete a template in the admin panel"),
        ..k(1, "h_data_templates", "data_templates", "Шаблони товарів")
    },
    Kind {
        editor: Editor::Other("horoshop_admin_dictionary_values"),
        delete: Delete::No("Use horoshop_admin_dictionary_delete"),
        ..k(207, "h_attribute_lists", "attribute_lists", "Довідники")
    },
    Kind {
        editor: Editor::Other("horoshop_admin_languages and horoshop_admin_language_set"),
        delete: Delete::No("Turn a language off with horoshop_admin_language_set"),
        ..k(339, "h_languages", "languages", "Мови")
    },
];

/// Other usual names of a kind. A name with two meanings is not here.
const ALSO: &[(&str, &str)] = &[
    ("categories", "pages"),
    ("category", "pages"),
    ("blog", "blog_posts"),
    ("posts", "blog_posts"),
    ("news", "blog_posts"),
    ("users", "customers"),
    ("clients", "customers"),
    ("comments", "reviews"),
    ("certificates", "coupons"),
    ("payments", "payment_methods"),
    ("payment_types", "payment_methods"),
    ("delivery", "delivery_methods"),
    ("delivery_types", "delivery_methods"),
    ("statuses", "order_statuses"),
    ("icons", "stickers"),
    ("webhooks", "webhook_subscribers"),
    ("templates", "data_templates"),
    ("product_templates", "data_templates"),
    ("dictionaries", "attribute_lists"),
    ("translations", "interface_translation"),
];

/// Finds a kind by its name or by its number.
pub fn find(key: &str) -> Result<&'static Kind> {
    let asked = key.trim().to_lowercase().replace([' ', '-'], "_");
    let q = ALSO.iter().find(|(name, _)| *name == asked).map_or(asked.as_str(), |(_, slug)| slug);
    ALL.iter()
        .find(|k| k.slug == q)
        .or_else(|| q.parse::<u32>().ok().and_then(|n| ALL.iter().find(|k| k.handler == n)))
        .or_else(|| ALL.iter().find(|k| k.table == q || k.slug.trim_end_matches('s') == q.trim_end_matches('s')))
        .ok_or_else(|| bad_args(format!("There is no entity «{key}»")).hint(format!("Entities: {}", ALL.iter().map(|k| k.slug).collect::<Vec<_>>().join(", "))))
}

/// Finds the number of a section in the menu of the panel.
fn in_menu(v: &Value, name: &str) -> Option<u32> {
    match v {
        Value::Object(m) => {
            if m.get("name").and_then(Value::as_str) == Some(name) {
                let url = m.get("old_admin_url").and_then(Value::as_str)?;
                return url.split("handler=").nth(1)?.split('&').next()?.parse().ok();
            }
            m.values().find_map(|x| in_menu(x, name))
        }
        Value::Array(a) => a.iter().find_map(|x| in_menu(x, name)),
        _ => None,
    }
}

impl Kind {
    pub fn has_form(&self) -> Result<()> {
        match self.editor {
            Editor::Other(how) => Err(bad_args(format!("The entity «{}» has its own operations", self.slug)).hint(format!("Use {how}"))),
            _ => Ok(()),
        }
    }

    pub fn is_single(&self) -> bool {
        matches!(self.editor, Editor::Single(_))
    }
}

impl Admin {
    /// The number of a kind in this store.
    pub async fn handler_of(&self, kind: &Kind) -> Result<u32> {
        let Some(name) = kind.menu else { return Ok(kind.handler) };
        let ask = async {
            let menu = self.core(Req::get_json("/core-api/admin/navigation")).await?;
            in_menu(&menu, name)
                .map(Value::from)
                .ok_or_else(|| Error::new(ErrorKind::NotFound, format!("The menu of this store has no section «{}»", kind.title)))
        };
        let v = self.memo.fact(&format!("handler-{name}"), DAY, ask).await?;
        Ok(v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(kind.handler))
    }

    /// The address of a record in the editor.
    pub async fn target(&self, kind: &Kind, id: &str, parent: Option<&str>) -> Result<Target> {
        kind.has_form()?;
        let mut t = Target::new(id, self.handler_of(kind).await?, kind.table).under(parent);
        t.show_pages = matches!(kind.handler, PAGES | BLOG);
        if let Editor::Single(url) = kind.editor {
            t.url = Some(url.into());
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn a_kind_is_found_by_name_number_and_table() {
        assert_eq!(find("brands").unwrap().handler, 349);
        assert_eq!(find("263").unwrap().slug, "coupons");
        assert_eq!(find("4").unwrap().slug, "pages");
        assert_eq!(find("h_news").unwrap().slug, "blog_posts");
        assert_eq!((find("Blog posts").unwrap().slug, find("filter-presets").unwrap().slug), ("blog_posts", "filter_presets"));
        assert!(find("nothing").unwrap_err().hint.unwrap().contains("coupons"));
        let names: HashSet<&str> = ALL.iter().map(|k| k.slug).collect();
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn a_usual_name_leads_to_its_kind() {
        assert_eq!(find("categories").unwrap().slug, "pages");
        for (name, slug) in ALSO {
            assert_eq!(find(name).unwrap().slug, *slug);
            assert!(ALL.iter().all(|k| k.slug != *name && k.table != *name), "{name} is already a name");
        }
    }

    #[test]
    fn the_menu_gives_the_number_of_this_store() {
        let menu = json!({"navigation":[{"name":"settings","children":[{"name":"settings_vchasno_payment_types","old_admin_url":"/adminLegacy/data.php?handler=468&x=1"}]}]});
        assert_eq!(in_menu(&menu, "settings_vchasno_payment_types"), Some(468));
        assert_eq!(in_menu(&menu, "other"), None);
    }
}
