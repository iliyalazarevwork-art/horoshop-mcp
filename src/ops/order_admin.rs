//! Orders in the admin panel.

use super::{Ctx, Op};
use crate::error::{Result, bad_args};
use serde_json::Value;

#[allow(dead_code)]
const GROUP: &str = "orders";

pub const OPS: &[Op] = &[];

/// Cancels an order and puts its goods back on stock.
pub async fn cancel_with_stock(_c: &Ctx, _number: i64) -> Result<Value> {
    Err(bad_args("Not ready"))
}
