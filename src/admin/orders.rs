//! The order card of the panel: open it, read it, find it by the order number, send it.
//!
//! The order number is not the record id of the panel, and no list of the panel
//! has the number. Only the heading of the card shows it.

use super::form::Form;
use super::session::{Admin, CHECKCODE};
use crate::error::{Result, bad_args, not_found, rejected, unexpected};
use crate::html::{self, Tag};
use crate::memo::DAY;
use crate::net::Req;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The list and the card of orders.
pub const HANDLER: u32 = 443;
const PROBES: usize = 40;
const OFFSET_FACT: &str = "order-id-offset";

/// The address of a card. Without `action=edit` the panel creates an empty order.
fn path(id: i64) -> String {
    format!("/adminLegacy/edit.php?id={id}&action=edit&handler={HANDLER}&checkcode={CHECKCODE}")
}

/// A record id as the panel has it. «addnew» and 0 would open a new order.
pub fn record_id(text: &str) -> Result<i64> {
    text.trim()
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| bad_args(format!("«{text}» is not a record id of an order")).hint("horoshop_admin_order_resolve gives it"))
}

pub enum Card {
    Open(Box<Order>),
    /// A cancelled order: the panel does not open it.
    Locked,
    Missing,
}

pub struct Order {
    pub id: i64,
    /// None: an empty draft, not an order.
    pub number: Option<i64>,
    page: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub code: i64,
    pub label: String,
    pub active: bool,
    pub can_return: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub article: String,
    pub title: String,
    pub price: String,
    pub quantity: String,
    pub sum: String,
}

/// The number in the heading «Редагування замовлення #143».
fn number_of(page: &str) -> Option<i64> {
    let h1 = html::tags(page).find(|t| t.opens("h1"))?;
    let text = html::text(html::inner(page, &h1));
    let digits: String = text.split_once('#')?.1.trim_start().chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

impl Order {
    /// The editor of the card. It holds every field that a save sends.
    pub fn form(&self) -> Result<Form> {
        Form::named(&self.page, "checkout-container").ok_or_else(|| unexpected("The order card has no editor form"))
    }

    /// The buttons of the status switcher.
    pub fn statuses(&self) -> Vec<Status> {
        statuses(&self.page)
    }

    pub fn lines(&self) -> Vec<Line> {
        lines(&self.page)
    }

    /// Quantity, delivery price, payment fee and total, as the card shows them.
    pub fn totals(&self) -> Value {
        totals(&self.page)
    }

    /// The comment of the buyer. It has no field, the card only shows it.
    pub fn customer_comment(&self) -> String {
        customer_comment(&self.page)
    }
}

fn statuses(page: &str) -> Vec<Status> {
    let (mut out, mut code, mut can_return) = (Vec::<Status>::new(), None, false);
    for t in html::tags(page).filter(|t| !t.close) {
        if t.is("input") {
            match t.raw_attr("name") {
                Some("status") => code = t.raw_attr("value").and_then(|v| v.parse().ok()),
                Some("return_quantity") => can_return = true,
                _ => {}
            }
        } else if t.is("a") && t.has_class("status-button") {
            if let Some(code) = code.take() {
                out.push(Status { code, label: html::text(html::inner(page, &t)), active: t.has_class("active"), can_return });
            }
            can_return = false;
        }
    }
    out
}

/// The cells of the row that starts with `row`.
fn cells<'a>(page: &'a str, row: &Tag<'a>) -> Vec<&'a str> {
    let inner = html::inner(page, row);
    let mut until = 0;
    let mut out = Vec::new();
    for t in html::tags(inner).filter(|t| t.opens("td")) {
        // A cell inside a cell is a part of it.
        if t.start >= until {
            let end = html::close_of(inner, &t).map_or(inner.len(), |c| c.start);
            out.push(&inner[t.end..end]);
            until = end;
        }
    }
    out
}

fn by_class(page: &str, class: &str) -> Option<String> {
    let t = html::tags(page).find(|t| !t.close && t.has_class(class))?;
    Some(html::text(html::inner(page, &t)))
}

fn lines(page: &str) -> Vec<Line> {
    html::tags(page)
        .filter(|t| t.opens("tr") && t.has_class("j-cart-product"))
        .map(|row| {
            let c = cells(page, &row);
            let cell = |i: usize| c.get(i).copied().unwrap_or("");
            let quantity = html::tags(cell(5)).find(|t| t.opens("input") && t.has_class("j-quantity-p")).and_then(|t| t.attr("value").map(|v| v.into_owned()));
            Line {
                article: html::text(cell(1)),
                title: html::text(cell(3)),
                price: by_class(cell(4), "price__active").unwrap_or_else(|| html::text(cell(4))),
                quantity: quantity.unwrap_or_else(|| html::text(cell(5))),
                sum: by_class(cell(6), "j-sum-p").unwrap_or_else(|| html::text(cell(6))),
            }
        })
        .collect()
}

fn totals(page: &str) -> Value {
    let mut out = Map::new();
    for (name, class) in [("quantity", "j-total-quantity"), ("delivery", "j-delivery-price"), ("paymentFee", "j-payment-price")] {
        if let Some(v) = by_class(page, class) {
            out.insert(name.into(), json!(v));
        }
    }
    // The total is the last row of the foot and has no class.
    let foot = html::tags(page).find(|t| t.opens("tfoot")).map(|t| html::inner(page, &t));
    let last = foot.and_then(|f| html::tags(f).filter(|t| t.opens("tr")).last().and_then(|r| cells(f, &r).last().map(|c| html::text(c))));
    if let Some(v) = last {
        out.insert("total".into(), json!(v));
    }
    Value::Object(out)
}

fn customer_comment(page: &str) -> String {
    let mut label_seen = false;
    for t in html::tags(page).filter(|t| t.opens("td")) {
        if label_seen && t.has_class("td2") {
            return html::text(html::inner(page, &t));
        }
        if t.has_class("td1") {
            let label = html::text(html::inner(page, &t));
            label_seen = label.starts_with("Коментар користувача") || label.starts_with("Комментарий пользователя");
        }
    }
    String::new()
}

/// The next record id to open in the search for an order number. `seen` has the number
/// of each opened id, or None when the card showed no number.
///
/// Ids and numbers both only grow, and empty drafts take ids without a number. So an id
/// is never below its number, and the difference between them changes slowly.
pub fn next_probe(seen: &BTreeMap<i64, Option<i64>>, number: i64, first: i64) -> Option<i64> {
    let known = || seen.iter().filter_map(|(id, n)| Some((*id, (*n)?)));
    let low = known().filter(|(_, n)| *n < number).map(|(id, _)| id).max().unwrap_or(number - 1);
    let high = known().filter(|(_, n)| *n > number).map(|(id, _)| id).min().unwrap_or(i64::MAX);
    if high - low <= 1 {
        return None;
    }
    let near = known().min_by_key(|(_, n)| (n - number).abs());
    let guess = near.map_or(first, |(id, n)| id + (number - n)).clamp(low + 1, high - 1);
    for step in 0.. {
        let (up, down) = (guess.saturating_add(step), guess - step);
        if let Some(id) = [up, down].into_iter().find(|id| *id > low && *id < high && !seen.contains_key(id)) {
            return Some(id);
        }
        if up >= high && down <= low {
            break;
        }
    }
    None
}

/// The store knows the number as cancelled. `newest`: no order has a later number.
#[derive(Clone, Copy)]
pub struct Cancelled {
    pub newest: bool,
}

/// The id of a cancelled order that has no readable number: the only closed card
/// between the orders with the number before and after it. For the newest order the
/// end of the table takes the place of the order after it.
pub fn closed_between(seen: &BTreeMap<i64, Option<i64>>, closed: &[i64], missing: &[i64], number: i64, cancelled: Cancelled) -> Option<i64> {
    let id_of = |n: i64| seen.iter().find(|(_, v)| **v == Some(n)).map(|(id, _)| *id);
    let low = id_of(number - 1).or((number == 1).then_some(0))?;
    let high = match id_of(number + 1) {
        Some(high) => high,
        // Two records in a row that do not exist, with every record before them read.
        None if cancelled.newest => {
            let end = *missing.iter().filter(|m| **m > low && missing.contains(&(**m + 1))).min()?;
            (low + 1..end).all(|id| seen.contains_key(&id)).then_some(end)?
        }
        None => return None,
    };
    let mut inside = closed.iter().filter(|id| **id > low && **id < high);
    let one = inside.next()?;
    inside.next().is_none().then_some(*one)
}

impl Admin {
    pub async fn order_card(&self, id: i64) -> Result<Card> {
        let r = self.send(Req::get(path(id)).follow(false)).await?;
        match r.status {
            300..=399 => Ok(Card::Locked),
            404 | 503 => Ok(Card::Missing),
            200 => {
                let page = r.text().into_owned();
                Ok(Card::Open(Box::new(Order { id, number: number_of(&page), page })))
            }
            s => Err(unexpected(format!("The order card {id}: HTTP {s}"))),
        }
    }

    /// Finds the card of an order number. For a cancelled order a closed card can be
    /// the answer.
    pub async fn find_order(&self, number: i64, cancelled: Option<Cancelled>, max_probes: Option<i64>) -> Result<(i64, Card)> {
        if number < 1 {
            return Err(bad_args("orderId starts at 1"));
        }
        let offset = self.memo.get(OFFSET_FACT, DAY * 30).and_then(|v| v.as_i64()).unwrap_or(0);
        let budget = max_probes.map_or(PROBES, |n| n.max(1) as usize);
        let (mut seen, mut closed, mut missing) = (BTreeMap::new(), Vec::new(), Vec::new());
        while seen.len() < budget {
            let Some(id) = next_probe(&seen, number, number + offset) else {
                break;
            };
            let card = self.order_card(id).await?;
            let found = match &card {
                Card::Open(o) => o.number,
                Card::Locked => {
                    closed.push(id);
                    None
                }
                Card::Missing => {
                    missing.push(id);
                    None
                }
            };
            seen.insert(id, found);
            if found == Some(number) {
                self.memo.put(OFFSET_FACT, json!(id - number));
                return Ok((id, card));
            }
            // The neighbours are needed to say which closed card is the cancelled order.
            if let Some(c) = cancelled
                && let Some(id) = closed_between(&seen, &closed, &missing, number, c)
            {
                return Ok((id, Card::Locked));
            }
        }
        let tried = seen.len();
        Err(if cancelled.is_some() {
            not_found(format!(
                "Order {number} is cancelled and the panel does not open it, so its record id is not certain. Closed records near it: {closed:?}"
            ))
            .hint("Pass adminId. horoshop_admin_list entity=orders shows the records")
        } else {
            not_found(format!("Order {number} was not found after {tried} records")).hint("Raise maxProbes, or pass adminId")
        })
    }

    /// Sends the card as the panel does it. Other addresses answer OK and save nothing.
    ///
    /// Returns what the panel complains about. It saves the other fields all the same,
    /// so only a second read says what was saved.
    pub async fn submit_order(&self, form: &Form) -> Result<Option<String>> {
        let mut fields: Vec<(String, String)> =
            form.pairs().into_iter().filter(|(n, _)| !["changeStatus", "status", "return_quantity", "leave-page"].contains(&n.as_str())).collect();
        fields.retain(|(n, _)| n != "theme" && n != "stay-on-page");
        fields.extend([("theme".into(), "admin".into()), ("stay-on-page".into(), "1".into())]);
        for again in [true, false] {
            let req = Req::post_form("/order/submit/", &fields).header("x-csrf-token", self.csrf().await?);
            let answer = self.ajax(req).await?;
            if answer.ok() {
                return Ok(None);
            }
            if !answer.text.contains("CSRF") {
                return Ok(Some(answer.message()));
            }
            if !again {
                return Err(rejected("The panel refused the security token twice"));
            }
            self.forget_csrf();
        }
        Err(unexpected("The panel did not answer the save of the order"))
    }

    /// The status buttons are forms of their own that post to the address of the card.
    pub async fn post_order_status(&self, id: i64, status: i64, return_stock: Option<bool>) -> Result<()> {
        let (id_text, status_text) = (id.to_string(), status.to_string());
        let mut fields = vec![("changeStatus", id_text.as_str()), ("status", status_text.as_str())];
        if let Some(back) = return_stock {
            fields.push(("return_quantity", if back { "1" } else { "0" }));
        }
        let r = self.send(Req::post_form(path(id), &fields)).await?;
        match r.status {
            200..=399 => Ok(()),
            s => Err(rejected(format!("The panel did not change the status: HTTP {s}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = r##"<h1 class='fl-l'>Редагування замовлення #143</h1>
      <form method=post><input type=hidden name=status value="1">
      <a title="Нове" class="status-button active" href="#" onClick="$(this).parent().submit(); return false;">Нове</a></form>
      <form method=post><input type=hidden name=status value="4"><input type='hidden' name='return_quantity' value='0'>
      <a class="final status-button " href="#" onClick=" var a = () => 1; ">Скасоване</a></form>
      <form id="checkout-container" name="editDoc"><table><tr><td class="td1 border"><div>Коментар користувача</div></td><td class="td2 border"> Дзвонити &amp; писати </td>
      </tr></table>
      <table><tr class="j-cart-product j-remove-container"><td class="border"><img src=x></td><td>ART-1</td><td></td><td> Shirt </td><td>
      <div class="price__active"> 899 грн </div></td>
      <td><input value="2" class="j-quantity-p j-ignore" type="text"></td><td><span class="j-sum-p">1798 грн</span><a></a></td></tr>
      <tfoot><tr><td>Кількість</td><td class="j-total-quantity">2</td></tr><tr class="j-delivery-price-container"><td>Доставка</td><td>
      <span class="j-delivery-price"> 0 грн </span></td></tr>
      <tr><td>Разом</td><td> 1798 грн </td></tr></tfoot></table></form>"##;

    #[test]
    fn a_card_gives_the_number_the_statuses_the_lines_and_the_totals() {
        assert_eq!(number_of(CARD), Some(143));
        assert_eq!(number_of("<h1>Нове замовлення</h1>"), None);
        let s = statuses(CARD);
        assert_eq!(
            s.iter().map(|s| (s.code, s.label.as_str(), s.active, s.can_return)).collect::<Vec<_>>(),
            [(1, "Нове", true, false), (4, "Скасоване", false, true)]
        );
        let l = lines(CARD);
        assert_eq!(
            (l[0].article.as_str(), l[0].title.as_str(), l[0].price.as_str(), l[0].quantity.as_str(), l[0].sum.as_str()),
            ("ART-1", "Shirt", "899 грн", "2", "1798 грн")
        );
        assert_eq!(totals(CARD), json!({"quantity":"2","delivery":"0 грн","total":"1798 грн"}));
        assert_eq!(customer_comment(CARD), "Дзвонити & писати");
    }

    /// A store: record id → order number. None is a cancelled order or a draft.
    fn search(store: &[(i64, Option<i64>)], number: i64, first: i64) -> (Option<i64>, usize) {
        let mut seen = BTreeMap::new();
        while seen.len() < PROBES {
            let Some(id) = next_probe(&seen, number, first) else {
                break;
            };
            let found = store.iter().find(|(i, _)| *i == id).and_then(|(_, n)| *n);
            seen.insert(id, found);
            if found == Some(number) {
                return (Some(id), seen.len());
            }
        }
        (None, seen.len())
    }

    #[test]
    fn a_number_is_found_in_a_few_probes() {
        // Three drafts took ids before number 1, two more before number 500.
        let store: Vec<(i64, Option<i64>)> = (1..=1000).map(|n| (n + if n < 500 { 3 } else { 5 }, Some(n))).collect();
        for n in [1, 2, 499, 500, 1000] {
            let (id, probes) = search(&store, n, n);
            assert_eq!(id, Some(n + if n < 500 { 3 } else { 5 }), "{n}");
            assert!(probes <= 6, "{n}: {probes}");
        }
        assert_eq!(search(&store, 700, 705), (Some(705), 1));
        // A guess over the end still comes back.
        assert_eq!(search(&store, 1000, 1012).0, Some(1005));
    }

    #[test]
    fn a_cancelled_order_is_the_one_closed_card_between_its_neighbours() {
        let store = [(1, Some(1)), (2, None), (3, Some(3))];
        assert_eq!(search(&store, 2, 2), (None, 2));
        let older = Cancelled { newest: false };
        let seen = BTreeMap::from([(1, Some(1)), (2, None), (3, Some(3))]);
        assert_eq!(closed_between(&seen, &[2], &[], 2, older), Some(2));
        assert_eq!(closed_between(&seen, &[], &[], 2, older), None);
        let two = BTreeMap::from([(1, Some(1)), (2, None), (3, None), (4, Some(3))]);
        assert_eq!(closed_between(&two, &[2, 3], &[], 2, older), None);
        let last = BTreeMap::from([(1, Some(1)), (2, None), (3, None), (4, None)]);
        assert_eq!(closed_between(&last, &[2], &[3, 4], 2, Cancelled { newest: true }), Some(2));
        assert_eq!(closed_between(&last, &[2], &[3, 4], 2, older), None);
        assert_eq!(closed_between(&last, &[2], &[3], 2, Cancelled { newest: true }), None);
    }

    #[test]
    fn only_a_real_record_id_opens_a_card() {
        assert_eq!(record_id(" 147 ").unwrap(), 147);
        for bad in ["addnew", "0", "-1", "1&del=1"] {
            assert!(record_id(bad).is_err(), "{bad}");
        }
        assert!(path(5).contains("&action=edit&"));
    }
}
