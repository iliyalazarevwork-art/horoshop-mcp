//! The languages of a store.
//!
//! The store accepts a text in a language that is off, says «saved» and drops it.
//! So a write with languages looks here first.

use super::session::Admin;
use crate::error::{Result, unexpected};
use crate::memo::TEN_MINUTES;
use crate::net::Req;
use crate::schema::lang_name;
use serde_json::{Value, json};

const KEY: &str = "languages";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lang {
    /// The number in field names: `names[i18n][3][title]`.
    pub id: u8,
    /// ua, ru, en, pl, ro.
    pub code: &'static str,
    /// Buyers see it.
    pub enabled: bool,
    /// The panel has fields for it.
    pub editable: bool,
    pub main: bool,
}

pub fn parse(v: &Value) -> Vec<Lang> {
    let flag = |x: &Value| x.as_bool().unwrap_or(false);
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let id = u8::try_from(l["id"].as_u64()?).ok()?;
            Some(Lang { id, code: lang_name(id), enabled: flag(&l["enabled"]), editable: flag(&l["is_displayed_in_admin"]), main: flag(&l["is_main"]) })
        })
        .collect()
}

impl Admin {
    pub async fn languages(&self) -> Result<Vec<Lang>> {
        let ask = async { self.core(Req::get_json("/core-api/admin/entity-languages")).await };
        let list = parse(&self.memo.fact(KEY, TEN_MINUTES, ask).await?);
        if list.is_empty() { Err(unexpected("The panel gave no languages")) } else { Ok(list) }
    }

    pub fn forget_languages(&self) {
        self.memo.forget(KEY);
    }

    /// The languages from the list that the store would drop, with the reason.
    pub async fn lost_languages(&self, codes: &[&str]) -> Result<Option<String>> {
        if codes.is_empty() {
            return Ok(None);
        }
        let known = self.languages().await?;
        let mut off: Vec<&str> = codes.iter().copied().filter(|c| known.iter().any(|l| l.code == *c && !l.editable)).collect();
        off.sort_unstable();
        off.dedup();
        Ok((!off.is_empty()).then(|| {
            format!(
                "The languages {} are off in this store: it says «saved» and can drop these texts. Turn a language on with horoshop_admin_language_set",
                off.join(", ")
            )
        }))
    }
}

pub fn to_json(l: &Lang) -> Value {
    json!({ "code": l.code, "id": l.id, "onSite": l.enabled, "inPanel": l.editable, "main": l.main })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_the_panel_is_read() {
        let l = parse(
            &json!([{"id":3,"title":"ua","enabled":true,"language_iso":"uk","is_displayed_in_admin":true,"is_main":true},{"id":1,"enabled":false,"is_displayed_in_admin":false,"is_main":false}]),
        );
        assert_eq!(l[0], Lang { id: 3, code: "ua", enabled: true, editable: true, main: true });
        assert!(!l[1].editable && l[1].code == "ru");
    }
}
