//! Creates a record and finds its id.

use super::edit::{Edit, NEW, Target, plan, report};
use super::kinds::{Kind, PAGES};
use super::list::Query;
use super::session::Admin;
use crate::error::{Error, Kind as ErrorKind, Result, needs_confirm};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Lists over this size are not compared row by row.
const COMPARE: usize = 2_000;

impl Admin {
    /// The ids of all records of a kind.
    async fn ids(&self, kind: &Kind, parent: Option<&str>) -> Result<HashSet<String>> {
        if kind.handler == PAGES {
            return Ok(self.pages().await?.into_iter().map(|p| p.id).collect());
        }
        let q = Query::all(self.handler_of(kind).await?).under(parent).first(COMPARE);
        Ok(self.list(&q).await?.rows.into_iter().map(|r| r.id).collect())
    }

    /// Creates a record. A dry run gives the plan. The answer has the new `id`.
    pub async fn create(&self, kind: &Kind, parent: Option<&str>, edit: &Edit, dry: bool) -> Result<Value> {
        let t = self.target(kind, NEW, parent).await?;
        let (form, before) = tokio::join!(self.form(&t), async { if dry { Ok(HashSet::new()) } else { self.ids(kind, parent).await } });
        let (mut form, before) = (form?, before?);
        let plan = plan(&mut form, edit)?;
        if dry {
            let mut out = plan.preview(edit);
            out["create"] = json!(kind.slug);
            return Ok(out);
        }
        if !plan.lost.is_empty() && !edit.allow_placeholder_loss {
            return Err(needs_confirm("The new text loses words that the store replaces with real values").hint("Keep them, or pass allowPlaceholderLoss:true"));
        }
        // The panel goes back to the list and never says the id.
        self.submit(&form, &edit.files).await?;
        let mut fresh: Vec<String> = self.ids(kind, parent).await?.difference(&before).cloned().collect();
        // Two people can create records at the same time. The newest id is ours most of the time,
        // and the second read below proves it.
        fresh.sort_by_key(|id| std::cmp::Reverse(id.parse::<u64>().unwrap_or(0)));
        let Some(id) = fresh.first() else {
            let open = form.unchosen();
            let more = if open.is_empty() { String::new() } else { format!(". Nothing is chosen in {}", open.join("; ")) };
            return Err(Error::new(ErrorKind::NotSaved, format!("The panel accepted the form, but «{}» has no new record", kind.title))
                .hint(format!("A required field is empty or a value is not unique{more}")));
        };
        let saved = self.form(&Target { id: id.clone(), ..t }).await?;
        let mut out = report(&plan, edit, &saved).map_err(|mut e| {
            e.message = format!("The record {id} is created, but not as asked. {}", e.message);
            e.hint(format!("Correct the record {id} with horoshop_admin_record_save, do not create it again"))
        })?;
        out["id"] = json!(id);
        Ok(out)
    }
}
