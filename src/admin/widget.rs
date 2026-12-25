//! The widgets of the store that the panel calls: `/_widget/<name>/<action>/`.

use super::session::{Admin, Ajax};
use crate::error::{Result, rejected};
use crate::net::Req;
use std::time::Duration;

/// The number of the address field: pages have 1, filter presets have 5537.
pub const PAGE_ADDRESS: &str = "1";
pub const PRESET_ADDRESS: &str = "5537";

/// The address of a page as the store will keep it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slug {
    pub slug: String,
    /// The node of the parent in the tree of addresses. Without it the store drops the slug.
    pub parent: String,
    pub link: String,
}

impl Ajax {
    /// The store did not understand the request: it lost the session or the token.
    pub fn lost(&self) -> bool {
        self.body.is_null() || self.http >= 400 || (self.status == "HTTP_ERROR" && self.response["code"] == 400) || self.text.contains("BAD_CSRF")
    }
}

impl Admin {
    /// Posts to a widget. The widgets lose a request from time to time and answer with
    /// a page of the store. `repeat` is for requests that are safe to send again.
    pub async fn widget<K: AsRef<str>, V: AsRef<str>>(&self, path: &str, fields: &[(K, V)], repeat: bool) -> Result<Ajax> {
        let tries = if repeat { self.opts.widget_retry } else { 1 };
        let mut n = 1;
        loop {
            let token = self.csrf().await?;
            let r = self.ajax(Req::post_form(path, fields).header("x-csrf-token", token)).await?;
            if !r.lost() || n >= tries {
                return Ok(r);
            }
            self.forget_csrf();
            self.log_in(None).await?;
            tokio::time::sleep(Duration::from_millis(400 * n as u64)).await;
            n += 1;
        }
    }

    /// Asks the store for the address of a page under this parent page. The store
    /// writes Latin letters and adds a number when the address is taken.
    pub async fn slug(&self, wanted: &str, param: &str, record: &str, parent_page: &str) -> Result<Slug> {
        let f = [("slug", wanted), ("param_id", param), ("record_id", record), ("parent_id", parent_page)];
        let r = self.widget("/_widget/zteel_params_url_Param/updateUriManually/", &f, true).await?.done("The address")?.response;
        let text = |k: &str| r[k].as_str().map(String::from).or_else(|| r[k].as_i64().map(|n| n.to_string())).unwrap_or_default();
        let s = Slug { slug: text("slug").trim_matches('\'').to_string(), parent: text("parent"), link: text("link") };
        if s.parent.is_empty() {
            return Err(rejected(format!("The store has no address for the parent page {parent_page}")).hint("Check the parent id with horoshop_pages_export"));
        }
        Ok(s)
    }
}
