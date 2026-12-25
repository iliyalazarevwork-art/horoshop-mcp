//! Finds operations by the words of a person: «зміни ціну», «редирект», «orders by date».

use super::{Access, Op, all};
use std::sync::LazyLock;

/// Words that are in almost every question and say nothing. Words of two letters are out too.
const NOISE: &[&str] = &[
    "horoshop", "admin", "the", "and", "for", "with", "from", "how", "all", "get", "для", "как", "все", "що", "как", "або", "или", "мне", "мені", "нужно",
    "треба", "від", "при", "про", "без", "под", "під", "над", "это", "цей", "мой", "мій", "хорошоп", "магазин", "магазину",
];

/// The start of a word that asks for a change, and of a word that asks for a look.
const CHANGE: &[&str] = &[
    "помен", "измен", "змин", "постав", "встанов", "установ", "созда", "створ", "добав", "дода", "удал", "видал", "включ", "увимк", "выключ", "виключ",
    "вимкн", "загруз", "завантаж", "отмен", "скасу", "обнов", "онов", "замен", "замин", "настро", "налашт", "сгенер", "згенер", "нов", "объедин", "обьедн",
    "обедн", "change", "set", "create", "add", "delete", "remove", "update", "upload", "new",
];
const LOOK: &[&str] = &[
    "покаж", "найд", "знайд", "список", "списк", "скольк", "скильк", "посмотр", "подив", "провер", "перевир", "какие", "яки", "отчет", "звит", "экспорт",
    "експорт", "выгруз", "вивантаж", "show", "list", "find", "read", "export",
];

/// Ukrainian and Russian write the same word with other letters: «редірект», «редирект».
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'і' | 'ї' | 'ы' => Some('и'),
            'є' | 'э' | 'ё' => Some('е'),
            'ґ' => Some('г'),
            'ь' | 'ъ' | '\'' | '’' | 'ʼ' => None,
            c => Some(c),
        })
        .collect()
}

pub fn words(s: &str) -> Vec<String> {
    static FOLDED: LazyLock<Vec<String>> = LazyLock::new(|| NOISE.iter().map(|n| fold(n)).collect());
    fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !FOLDED.iter().any(|n| n == w)).map(String::from).collect()
}

/// The start of a word without its ending: «ціну», «ціни», «цін» are one word.
fn stem(w: &str) -> String {
    let n = w.chars().count();
    let keep = match n {
        0..=3 => n,
        4..=5 => n - 1,
        6..=8 => n - 2,
        _ => n - 3,
    };
    w.chars().take(keep.max(3)).collect()
}

/// One word of the question.
struct Asked {
    stem: String,
    /// A short word has no ending to cut: «int» is not «into».
    short: Option<String>,
}

impl Asked {
    fn of(word: &str) -> Asked {
        Asked { stem: stem(word), short: (word.chars().count() <= 3).then(|| word.to_string()) }
    }

    fn is(&self, word: &str) -> bool {
        match &self.short {
            None => word.starts_with(&self.stem),
            // «тег» is also «теги» and «тегів», «seo» is only «seo».
            Some(s) => word.strip_prefix(s.as_str()).is_some_and(|rest| rest.is_empty() || (!s.is_ascii() && rest.chars().count() <= 2)),
        }
    }
}

/// The words of a question, ready to look for in texts.
pub struct Question(Vec<Asked>);

impl Question {
    pub fn of(text: &str) -> Question {
        Question(words(text).iter().map(|w| Asked::of(w)).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// For every word: how good the best place is that has it. 0: no text has this word.
    pub fn places(&self, texts: &[Vec<String>], places: &[f64]) -> Vec<f64> {
        let best = |w: &Asked| texts.iter().zip(places).filter(|(t, _)| t.iter().any(|x| w.is(x))).map(|(_, p)| *p).fold(0.0, f64::max);
        self.0.iter().map(best).collect()
    }
}

/// An operation with the words of its name, of its topic and of its description.
struct Entry {
    op: &'static Op,
    texts: [Vec<String>; 3],
}

/// The operations never change, so their words are cut one time.
static INDEX: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    all()
        .map(|op| {
            let params: String = op.params.iter().map(|p| format!(" {}", p.name)).collect();
            Entry { op, texts: [words(op.name), words(&format!("{} {} {}", op.title, op.words, op.group)), words(&format!("{} {params}", op.about))] }
        })
        .collect()
});

/// A word in the name says more than one in the description.
const PLACES: [f64; 3] = [3.0, 2.5, 1.0];
/// «Поміняй» wants a write, «покажи» wants a read.
const RIGHT_KIND: f64 = 1.35;

/// The best operations for the question, the best one first.
pub fn search(query: &str, group: Option<&str>, limit: usize) -> Vec<&'static Op> {
    search_where(query, limit, |o| group.is_none_or(|g| o.group == g))
}

pub fn search_where(query: &str, limit: usize, allow: impl Fn(&Op) -> bool) -> Vec<&'static Op> {
    let ops: Vec<&Entry> = INDEX.iter().filter(|e| allow(e.op)).collect();
    let question = words(query);
    let asked: Vec<Asked> = question.iter().map(|w| Asked::of(w)).collect();
    if asked.is_empty() {
        return ops.into_iter().take(limit).map(|e| e.op).collect();
    }
    let starts = |list: &[&str]| question.iter().any(|w| list.iter().any(|x| w.starts_with(x)));
    let (change, look) = (starts(CHANGE), starts(LOOK));
    let has = |text: &[String], w: &Asked| text.iter().any(|t| w.is(t));
    // A rare word separates operations better than a common one.
    let weight: Vec<f64> = asked
        .iter()
        .map(|w| {
            let n = ops.iter().filter(|e| e.texts.iter().any(|t| has(t, w))).count();
            ((ops.len() as f64 + 1.0) / (n as f64 + 1.0)).ln() + 0.3
        })
        .collect();
    let score = |e: &Entry| -> f64 {
        let place = |w: &Asked| e.texts.iter().zip(PLACES).find(|(t, _)| has(t, w)).map_or(0.0, |(_, p)| p);
        let sum: f64 = asked.iter().zip(&weight).map(|(w, weight)| place(w) * weight).sum();
        let fits = if e.op.access == Access::Read { look } else { change };
        if fits { sum * RIGHT_KIND } else { sum }
    };
    let mut scored: Vec<(f64, &Entry)> = ops.into_iter().map(|e| (score(e), e)).filter(|(s, _)| *s > 0.0).collect();
    // The sort is stable: equal operations keep the order of the list.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, e)| e.op).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_word_is_not_the_start_of_another_word() {
        assert!(Asked::of("тег").is("теги") && Asked::of("css").is("css") && Asked::of("ціну").is("ціни"));
        assert!(!Asked::of("int").is("into") && !Asked::of("css").is("cssx") && !Asked::of("тег").is("тегування"));
    }

    /// The questions are real tasks of store owners. The operation must be in the first three.
    #[test]
    fn a_task_of_a_store_owner_finds_its_operation() {
        let mut lost = Vec::new();
        for (q, name) in [
            ("покажи замовлення за вчора", "orders_get"),
            ("статусы заказов список", "orders_get_statuses"),
            ("export products of a category", "catalog_export"),
            ("поміняти телефон магазину", "admin_store_contacts"),
            ("подключить пиксель фейсбук facebook", "admin_tracking_set"),
            ("згенерувати промокоди", "admin_coupons_generate"),
            ("вимкнути доставку самовивіз", "admin_checkout_option_set"),
            ("редирект со старого адреса", "admin_redirect_create"),
            ("змінити колір кнопки", "admin_design_set"),
            ("свій css", "admin_css_get"),
            ("які кольори сайту можна змінити", "admin_design_options"),
            ("цвет шапки сайта", "admin_design_options"),
            ("шрифт на сайте", "admin_design_options"),
            ("встановити готовий дизайн", "admin_design_apply"),
            ("какие есть шаблоны дизайна", "admin_design_gallery"),
            ("повернути старий дизайн", "admin_design_rollback"),
            ("переставити блоки на головній", "admin_design_block_move"),
            ("убрать блок бренды с главной", "admin_design_block_move"),
            ("какие блоки на странице товара", "admin_design_blocks"),
            ("поміняти картинку банера", "admin_banner_update"),
            ("выключить баннер", "admin_banner_update"),
            ("список баннеров", "admin_banners"),
            ("два баннера рядом на главной", "admin_banner_place_set"),
            ("скасувати замовлення і повернути на склад", "admin_order_status_change"),
            ("найди товар по артикулу", "get_product"),
            ("поменяй цену товара", "admin_products_price_set"),
            ("загрузить фото к товару", "admin_import_images"),
            ("создать категорию", "admin_category_create"),
            ("скидка на категорию", "admin_category_update"),
            ("seo title категории", "admin_page_seo_set"),
            ("добавить баннер на главную", "admin_banner_create"),
            ("статья в блог", "admin_blog_post_create"),
            ("новый бренд", "admin_record_save"),
            ("значения справочника цвет", "admin_dictionary_values"),
            ("поля шаблона товара", "admin_template_schema"),
            ("включить английский язык", "admin_language_set"),
            ("перевод кнопки купить", "admin_interface_translation_get"),
            ("экспорт клиентов", "users_export"),
            ("отзывы на модерации", "admin_list"),
            ("вебхук нового заказа", "hooks_subscribe"),
            ("печать накладной", "admin_order_print_url"),
            ("отчёт продаж за месяц", "admin_reports_dashboard"),
            ("проверить купон в корзине", "cart_apply_coupon"),
            ("способы доставки", "delivery_export"),
            ("карта сайта sitemap", "admin_sitemap_status"),
            ("фид для rozetka", "admin_feed_list"),
            ("импорт прайса из excel", "admin_price_import_run"),
            ("объединить товары в модификации", "admin_products_merge"),
            ("удалить товары", "admin_record_delete"),
            ("змінити залишки на складі", "admin_product_stock_set"),
            ("скільки я продав минулого тижня", "admin_reports_dashboard"),
        ] {
            let found: Vec<&str> = search(q, None, 3).iter().map(|o| o.name.trim_start_matches("horoshop_")).collect();
            if !found.contains(&name) {
                lost.push(format!("{q}: want {name}, got {}", found.join(", ")));
            }
        }
        assert!(lost.is_empty(), "\n{}", lost.join("\n"));
    }
}
