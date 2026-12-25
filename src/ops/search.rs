//! Finds operations by the words of a person: «зміни ціну», «редирект», «orders by date».

use super::{Op, all};
use std::collections::HashMap;

/// Words that are in almost every question and say nothing.
const NOISE: &[&str] = &[
    "horoshop", "admin", "int", "the", "and", "for", "with", "from", "how", "all", "get", "для", "как", "все", "що", "как", "або", "или", "мне", "мені", "нужно", "треба", "хорошоп", "магазин", "магазину",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1 && !NOISE.contains(w)).map(String::from).collect()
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

/// The best operations for the question, the best one first.
pub fn search(query: &str, group: Option<&str>, limit: usize) -> Vec<&'static Op> {
    search_where(query, limit, |o| group.is_none_or(|g| o.group == g))
}

pub fn search_where(query: &str, limit: usize, allow: impl Fn(&Op) -> bool) -> Vec<&'static Op> {
    let asked: Vec<String> = words(query).iter().map(|w| stem(w)).collect();
    let ops: Vec<&'static Op> = all().filter(|o| allow(o)).collect();
    if asked.is_empty() {
        return ops.into_iter().take(limit).collect();
    }
    // Each operation has three texts. A word in the name says more than one in the description.
    let texts: Vec<[Vec<String>; 3]> = ops
        .iter()
        .map(|o| {
            let params: String = o.params.iter().map(|p| format!(" {}", p.name)).collect();
            [words(o.name), words(&format!("{} {} {}", o.title, o.words, o.group)), words(&format!("{} {params}", o.about))]
        })
        .collect();
    let has = |text: &[String], w: &str| text.iter().any(|t| t.starts_with(w));
    // A rare word separates operations better than a common one.
    let weight: HashMap<&str, f64> = asked
        .iter()
        .map(|w| {
            let n = texts.iter().filter(|t| t.iter().any(|x| has(x, w))).count();
            (w.as_str(), ((ops.len() as f64 + 1.0) / (n as f64 + 1.0)).ln() + 0.3)
        })
        .collect();
    let mut scored: Vec<(f64, usize)> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let s: f64 = asked
                .iter()
                .map(|w| {
                    let place = if has(&t[0], w) { 3.0 } else if has(&t[1], w) { 2.5 } else if has(&t[2], w) { 1.0 } else { 0.0 };
                    place * weight[w.as_str()]
                })
                .sum();
            (s, i)
        })
        .filter(|(s, _)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, i)| ops[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_in_three_languages_finds_the_operation() {
        for (q, name) in [
            ("покажи замовлення за вчора", "horoshop_orders_get"),
            ("статусы заказов список", "horoshop_orders_get_statuses"),
            ("export products of a category", "horoshop_catalog_export"),
        ] {
            let found: Vec<&str> = search(q, None, 5).iter().map(|o| o.name).collect();
            assert!(found.contains(&name), "{q}: {found:?}");
        }
    }
}
