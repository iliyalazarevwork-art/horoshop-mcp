//! Ready tasks for the menu of the client. The text becomes the message of the
//! person, so it is in Ukrainian and says what a person would say.

use serde_json::{Value, json};

struct Prompt {
    name: &'static str,
    title: &'static str,
    about: &'static str,
    /// Name, description, required.
    args: &'static [(&'static str, &'static str, bool)],
    text: Text,
}

/// Makes the text. It asks for an argument with a name and a default.
type Text = fn(&dyn Fn(&str, &str) -> String) -> String;

const ONLY_READ: &str = "Нічого не змінюй.";
const SAFE: &str = "Спочатку покажи таблицю «поле, було, стане» (dryRun). Записуй лише після мого «застосовуй». Після запису покажи, що збереглося.";
const STORE: (&str, &str, bool) = ("store", "Назва магазину. Можна пропустити, якщо магазин один", false);

const ALL: &[Prompt] = &[
    Prompt {
        name: "store_health",
        title: "Перевірка магазину",
        about: "Доступи, індексація, фіди і продажі одним звітом. Без змін.",
        args: &[STORE],
        text: |g| {
            format!(
                "Перевір магазин {}і дай короткий звіт. {ONLY_READ}\nОдним horoshop_batch прочитай: horoshop_check_auth, horoshop_admin_sitemap_status, horoshop_admin_robots_get, horoshop_admin_seo_settings_get, horoshop_admin_feed_list, horoshop_admin_reports_dashboard.\nУ звіті таблиця: що перевірив, стан, що зробити. Першим рядком те, що зараз втрачає гроші.",
                g("store", "")
            )
        },
    },
    Prompt {
        name: "category_seo",
        title: "SEO категорії",
        about: "Заголовок, опис і H1 категорії: план, потім запис після підтвердження.",
        args: &[STORE, ("category", "Назва або адреса категорії", true), ("keywords", "Запити покупців через кому", false)],
        text: |g| {
            format!(
                "Підготуй SEO для категорії «{}» {}.\nЗнайди категорію через horoshop_pages_export, прочитай її поля через horoshop_admin_page_get. {}Напиши title до 60 знаків, description до 160 знаків і H1 для кожної мови, яка увімкнена в магазині. Записуй через horoshop_admin_category_update.\n{SAFE}",
                g("category", ""),
                g("store", ""),
                g("keywords", "Візьми до уваги запити: ")
            )
        },
    },
    Prompt {
        name: "products_without_photos",
        title: "Товари без фото",
        about: "Товари без жодного зображення, спершу ті, що в наявності. Без змін.",
        args: &[STORE, ("limit", "Скільки товарів перевірити. Без числа: 500", false)],
        text: |g| {
            let n = g("limit", "");
            format!(
                "Знайди товари без фото {}. Перевір {} товарів через horoshop_catalog_export з includedParams article, title, price, presence, images. Покажи таблицю: артикул, назва, ціна, наявність. Спершу товари в наявності. Наприкінці скажи, скільки перевірено і скільки без фото. {ONLY_READ}",
                g("store", ""),
                if n.is_empty() { "500".into() } else { n }
            )
        },
    },
    Prompt {
        name: "orders_digest",
        title: "Зведення замовлень",
        about: "Сума, середній чек, статуси, джерела і популярні товари за період.",
        args: &[STORE, ("period", "Період: «за тиждень», «вересень», «01.09–15.09»", false)],
        text: |g| {
            let p = g("period", "");
            format!(
                "Зроби зведення замовлень {}{}. Візьми їх через horoshop_orders_get. Порахуй кількість, суму, середній чек, розподіл за статусами, п'ять популярних товарів і джерела за utm_source та utm_campaign. Порожнє джерело називай «невідомо». Порівняй з таким самим попереднім періодом. Рахуй програмно, не на око. {ONLY_READ}",
                g("store", ""),
                if p.is_empty() { "за останні 7 днів".into() } else { p }
            )
        },
    },
    Prompt {
        name: "feeds_check",
        title: "Фіди маркетплейсів",
        about: "Які фіди увімкнено, чи відкриваються вони, що не зіставлено. Без змін.",
        args: &[STORE],
        text: |g| {
            format!(
                "Перевір фіди маркетплейсів {}. Прочитай horoshop_admin_feed_list з probe:true. Для кожного увімкненого фіда прочитай horoshop_admin_feed_params_get і horoshop_admin_feed_categories_get. Покажи таблицю: майданчик, адреса, коли згенеровано, що не зіставлено. {ONLY_READ}",
                g("store", "")
            )
        },
    },
    Prompt {
        name: "redirects_from_list",
        title: "301 редиректи списком",
        about: "Пари старих і нових адрес: перевірка циклів і дублів, потім запис.",
        args: &[STORE, ("pairs", "По одній парі в рядку: стара адреса, пробіл, нова адреса", true)],
        text: |g| {
            format!(
                "Створи 301 редиректи {}за списком:\n\n{}\n\nПеревір наявні через horoshop_admin_redirect_list: чи немає дубля, ланцюжка або циклу. Створюй через horoshop_admin_redirect_bulk_create.\n{SAFE}",
                g("store", ""),
                g("pairs", "")
            )
        },
    },
    Prompt {
        name: "price_change",
        title: "Зміна цін з відкатом",
        about: "Зміна цін за списком артикулів або категорією з даними для відкату.",
        args: &[STORE, ("scope", "Артикули через кому або назва категорії", true), ("change", "Що зробити: «+10%», «-50 грн», «899»", true)],
        text: |g| {
            format!(
                "Зміни ціни {}: {} → {}.\nЗнайди товари через horoshop_catalog_export. Скажи, скільки їх і яка найбільша зміна у відсотках. Записуй через horoshop_admin_products_price_set. Збережи у відповіді блок `rollback`, щоб повернути старі ціни.\n{SAFE}",
                g("store", ""),
                g("scope", ""),
                g("change", "")
            )
        },
    },
];

pub fn list() -> Vec<Value> {
    ALL.iter()
        .map(|p| {
            let args: Vec<Value> = p.args.iter().map(|(n, d, r)| json!({ "name": n, "description": d, "required": r })).collect();
            json!({ "name": p.name, "title": p.title, "description": p.about, "arguments": args })
        })
        .collect()
}

pub fn get(name: &str, args: &Value) -> Option<Value> {
    let p = ALL.iter().find(|p| p.name == name)?;
    let value = |key: &str, before: &str| {
        let v = args[key].as_str().unwrap_or("").trim();
        match (key, v) {
            (_, "") => String::new(),
            ("store", v) => format!("у магазині {v} "),
            (_, v) => format!("{before}{v}{}", if before.is_empty() { "" } else { ". " }),
        }
    };
    let text = (p.text)(&value);
    Some(json!({ "description": p.about, "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_names_only_operations_that_exist() {
        for p in ALL {
            let v = get(p.name, &json!({"store":"a","category":"Кава","pairs":"/a /b","scope":"A-1","change":"+10%"})).unwrap();
            let text = v["messages"][0]["content"]["text"].as_str().unwrap().to_string();
            for w in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with("horoshop_")) {
                assert!(crate::ops::find(w).is_some(), "{}: {w}", p.name);
            }
            assert!(!text.contains("  "), "{text}");
        }
        assert!(get("nothing", &json!({})).is_none());
    }
}
