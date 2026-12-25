//! The settings of a store: switches and texts with clear names.
//!
//! The panel keeps them on one page with about 370 fields. One table here gives
//! each setting a short name, and from that table come the parameters, the
//! reading and the saving.

use super::records::{is_secret, masked};
use super::{Ctx, Op};
use crate::admin::edit::Target;
use crate::admin::{Edit, Form};
use crate::error::{Result, bad_args};
use crate::html;
use crate::op;
use crate::schema::{Args, DRY, LANG, Param, T, lang_index, opt, text_of};
use serde_json::{Map, Value, json};

const GROUP: &str = "settings";
pub const PAGE: &str = "/adminLegacy/utils/site_settings.php";
const SEO_PAGE: &str = "/adminLegacy/utils/additional_seo_settings.php";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Switch,
    Text,
    /// A text of its own for each language.
    Words,
    Int,
    /// A value from the list of the panel.
    Choice,
    /// A key. The answer shows only its length.
    Secret,
}

struct Setting {
    key: &'static str,
    field: &'static str,
    kind: Kind,
    about: &'static str,
}

const fn s(key: &'static str, field: &'static str, kind: Kind, about: &'static str) -> Setting {
    Setting { key, field, kind, about }
}

use Kind::{Choice, Int, Secret, Switch, Text, Words};

const TRACKING: &[Setting] = &[
    s("scriptOnTop", "extra[script_on_top]", Text, "Code after the tag <body> on every page"),
    s("scriptOnBottom", "extra[script_on_bottom]", Text, "Code before </body>"),
    s("scriptInHead", "extra[script_in_head]", Text, "Code inside <head>"),
    s("ga4Id", "extra[ga_auth_project_name]", Text, "Id of the GA4 resource"),
];

const CHECKOUT: &[Setting] = &[
    s("showEmail", "extra[order_show_email]", Switch, "Show the e-mail field"),
    s("requireEmail", "extra[order_required_email]", Switch, "The e-mail is required"),
    s("requireAuthorization", "extra[order_required_authorization]", Switch, "A known e-mail must sign in"),
    s("newsletterSubscription", "extra[newsletter_subscription]", Switch, "Show the consent to a newsletter"),
    s("newsletterSubscriptionDefault", "extra[newsletter_subscription_default]", Switch, "The consent is on from the start"),
    s("showCouponCode", "extra[show_coupon_code]", Switch, "Show the coupon field"),
    s("showCountries", "extra[show_countries]", Switch, "Show the country field"),
    s("phoneMask", "extra[enable_phone_mask_on_input]", Switch, "Phone mask for Ukraine"),
    s("orderWithoutCallback", "extra[order_without_callback]", Switch, "Show «Do not call me to confirm»"),
    s("orderWithoutCallbackDefault", "extra[order_without_callback_default]", Switch, "«Do not call» is on from the start"),
    s("commentFieldExpanded", "extra[comment_field_expanded]", Switch, "The comment field is open"),
    s("quickOrderEnabled", "extra[order_quick_enabled]", Switch, "Quick order"),
    s("quickOrderShowName", "extra[order_quick_show_name]", Switch, "Quick order: ask the name"),
    s("quickOrderShowEmail", "extra[order_quick_show_email]", Switch, "Quick order: ask the e-mail"),
    s("quickOrderPriorityMobile", "extra[order_quick_priority_mobile]", Switch, "Quick order goes first on a phone"),
];

const CATALOG: &[Setting] = &[
    s("groupModifications", "extra[group_modifications]", Switch, "Group products by variants"),
    s("useGeneratedTitle", "extra[use_generated_title]", Switch, "Make titles for variants"),
    s("compareItems", "extra[compare_items]", Switch, "Comparison of products"),
    s("allowListView", "extra[allow_list_view]", Switch, "Products as a list"),
    s("currencyRoundTo", "extra[currency_round_to]", Int, "Digits after the point in prices"),
    s("primarySort", "extra[primary_sort]", Choice, "First sorting of the catalog"),
    s("newIconDaysDuration", "extra[new_icon_days_duration]", Int, "Days with the sticker «New»"),
    s("accessMultiplicity", "extra[access_multiplicity]", Switch, "Step of the quantity in the cart"),
    s("accessUnitsOfMeasurement", "extra[access_units_of_measurement]", Switch, "Units of measurement"),
    s("accessWholesalePrices", "extra[access_wholesale_prices]", Switch, "Wholesale prices by quantity"),
    s("accessMinOrder", "extra[access_min_order]", Switch, "Minimal order"),
    s("useResiduesByStock", "extra[catalog_use_residues_by_stock]", Switch, "Stock accounting"),
    s("productsSetEnabled", "extra[products_set_enabled]", Switch, "Product sets"),
    s("giftsEnabled", "extra[gifts_enabled]", Switch, "Gifts"),
    s("specifyPrice", "extra[specify_price]", Switch, "Button «Ask the price»"),
    s("digitalProductsEnabled", "extra[digital_products_enabled]", Switch, "Digital products"),
    s("cartAddOpen", "extra[cart_add_open]", Switch, "Open the cart after a product is added"),
    s("checkAllParams", "extra[check_all_params]", Switch, "Similar products match in all characteristics"),
    s("hintType", "extra[hint_type]", Choice, "Look of the hints for characteristics"),
    s("mobileCardView", "extra[mobile_card_view]", Switch, "Big tiles on a phone"),
    s("highlightUnavailableModifications", "extra[highlight_unavailable_modifications]", Switch, "Mark variants that are out of stock"),
    s("highlightMissingModifications", "extra[highlight_missing_modifications]", Switch, "Mark variants that do not exist"),
    s("contentCopyProtection", "extra[content_copy_protection]", Switch, "Protect texts from copying"),
    s("omnibusPrice", "extra[enabled_omnibus_price]", Switch, "Show the lowest price of 30 days (Omnibus)"),
];

const BRAND: &[Setting] = &[
    s("siteName", "extra[site_name]", Text, "Store name"),
    s("headerSite", "header_site", Words, "Common part of page titles"),
    s("siteDescription", "site_description", Words, "Description for social networks"),
    s("slogan", "slogan", Words, "Slogan in the header"),
    s("copyright", "copyright", Words, "Copyright in the footer"),
    s("aboutStore", "seo_text", Words, "«About the store» on the home page, HTML"),
    s("timezone", "extra[timezone]", Choice, "Time zone"),
    s("multicurrencyEnabled", "extra[multicurrency_enabled]", Switch, "Several currencies"),
    s("commentsModeration", "extra[comments_moderation]", Switch, "Check reviews before they show"),
    s("onlinePaymentModeration", "extra[online_payment_moderation]", Switch, "Check online payments by hand"),
    s("gmapApiKey", "extra[gmap_api_key]", Text, "Google Maps key"),
    s("mapCode", "extra[map_code]", Text, "HTML code of the map"),
];

const SOCIAL: &[Setting] = &[
    s("facebookAuth", "extra[facebook_auth_enabled]", Switch, "Sign in with Facebook"),
    s("googleAuth", "extra[google_auth_enabled]", Switch, "Sign in with Google"),
    s("linkedInAuth", "extra[linked_in_auth_enabled]", Switch, "Sign in with LinkedIn"),
];

const INFO: &[Setting] = &[
    s("siteName", "extra[site_name]", Text, "Store name"),
    s("address", "address", Words, "Address"),
    s("timetable", "timetable", Words, "Working hours, e.g. «Пн–Пт 10:00–19:00»"),
    s("infoDelivery", "info_delivery", Words, "Product page, tab «Доставка», HTML"),
    s("infoPayment", "info_payment", Words, "Product page, tab «Оплата», HTML"),
    s("infoReturn", "info_return", Words, "Product page, tab «Повернення», HTML"),
    s("infoWarranty", "info_warranty", Words, "Product page, tab «Гарантія», HTML"),
    s("infoConsult", "info_consult", Words, "Product page, tab «Консультація», HTML"),
];

const FISCAL: &[Setting] = &[
    s("enabled", "extra[checkbox_is_enabled]", Switch, "Fiscal receipts on"),
    s("automaticReceipts", "extra[checkbox_automatic_receipts]", Switch, "Make receipts automatically"),
    s("useTax", "extra[checkbox_use_tax]", Switch, "Send taxes"),
    s("login", "extra[checkbox_login]", Secret, "Cashier login"),
    s("password", "extra[checkbox_password]", Secret, "Cashier password"),
    s("cashboxLicenseKey", "extra[checkbox_cashbox_license_key]", Secret, "Licence key of the cash desk"),
    s("sendCheckOnEmail", "extra[checkbox_send_check_on_email]", Switch, "Send receipts by e-mail"),
    s("sendCheckViaSms", "extra[checkbox_send_check_via_sms]", Switch, "Send receipts by SMS"),
    s("footer", "extra[checkbox_footer]", Text, "Text at the end of a receipt"),
    s("deliveryTitle", "extra[checkbox_delivery_title]", Text, "Name of the delivery in a receipt"),
    s("paymentTitle", "extra[checkbox_payment_title]", Text, "Name of the payment fee in a receipt"),
    s("deliveryAsProduct", "extra[checkbox_delivery_as_product]", Switch, "Delivery is a line of the receipt"),
    s("deliveryArticle", "extra[checkbox_delivery_article]", Text, "Article of the delivery"),
    s("paymentAsProduct", "extra[checkbox_payment_as_product]", Switch, "The fee is a line of the receipt"),
    s("paymentArticle", "extra[checkbox_payment_article]", Text, "Article of the fee"),
    s("deliveryTaxCode", "extra[checkbox_delivery_tax_code]", Choice, "Tax code of the delivery"),
    s("paymentTaxCode", "extra[checkbox_payment_tax_code]", Choice, "Tax code of the fee"),
];

const SEO: &[Setting] = &[
    s("paginationCanonicalFirstPage", "extra[pagination_canonical_on_first_page]", Switch, "Canonical of page 2, 3… leads to page 1"),
    s("paginationNoindex", "extra[pagination_noindex]", Switch, "noindex on page 2, 3…"),
    s("seoTextWithGetParams", "extra[enabled_seo_text_with_get_params]", Switch, "Keep the SEO text on addresses with ?param="),
    s("catalogInBreadcrumbs", "extra[show_catalog_in_breadcrumbs]", Switch, "«Catalog» in the breadcrumbs"),
    s("brandInBreadcrumbs", "extra[show_brand_in_breadcrumbs]", Switch, "The brand in the breadcrumbs of a product"),
];

const SECTIONS: &[(&str, &[Setting])] =
    &[("tracking", TRACKING), ("checkout", CHECKOUT), ("catalog", CATALOG), ("brand", BRAND), ("social", SOCIAL), ("info", INFO), ("prro", FISCAL)];

const LANG_PARAM: Param = opt("lang", LANG, "Language of the texts. Default: the main one");

impl Kind {
    const fn ty(self) -> T {
        match self {
            Switch => T::Bool,
            Int => T::Int,
            Text | Words | Choice | Secret => T::Str,
        }
    }
}

/// The parameters of an operation from its settings.
const fn params<const N: usize>(list: &[Setting], extra: &[Param]) -> [Param; N] {
    let mut out = [DRY; N];
    let mut i = 0;
    while i < list.len() {
        out[i] = opt(list[i].key, list[i].kind.ty(), list[i].about);
        i += 1;
    }
    let mut k = 0;
    while k < extra.len() {
        out[i + k] = extra[k];
        k += 1;
    }
    assert!(i + k == N);
    out
}

const TRACKING_P: [Param; TRACKING.len() + 1] = params(TRACKING, &[DRY]);
const CHECKOUT_P: [Param; CHECKOUT.len() + 1] = params(CHECKOUT, &[DRY]);
const CATALOG_P: [Param; CATALOG.len() + 1] = params(CATALOG, &[DRY]);
const BRAND_P: [Param; BRAND.len() + 2] = params(BRAND, &[LANG_PARAM, DRY]);
const SOCIAL_P: [Param; SOCIAL.len() + 1] = params(SOCIAL, &[DRY]);
const INFO_P: [Param; INFO.len() + 2] = params(INFO, &[LANG_PARAM, DRY]);
const FISCAL_P: [Param; FISCAL.len() + 1] = params(FISCAL, &[DRY]);
const SEO_P: [Param; SEO.len() + 1] = params(SEO, &[DRY]);

pub const OPS: &[Op] = &[
    op!(Read "horoshop_admin_settings_get", "Read the settings", "The settings of the store by section, by name, or by a search in the settings page of the panel.",
        "налаштування настройки магазину прочитать параметри",
        [
            opt("section", T::Enum(&["tracking", "checkout", "catalog", "brand", "social", "info", "prro"]), "Default: every section"), opt("keys", T::List(&T::Str), "Names, e.g. [\"showCouponCode\"]"),
            opt("fields", T::List(&T::Str), "Field names of the panel, e.g. [\"extra[timezone]\"]"), opt("search", T::Str, "A word from the page, e.g. «Нова пошта»: gives fields with values"),
            LANG_PARAM, opt("catalog", T::Bool, "Only the list of names and fields"), opt("index", T::Bool, "Every field of the page with its label, without values"),
        ], get),
    Op {
        params: &CHECKOUT_P,
        ..op!(Write "horoshop_admin_settings_checkout", "Checkout settings", "Changes the order form. Without parameters it shows the values.",
        "оформлення замовлення оформление заказа email купон телефон маска швидке быстрый заказ", [], checkout)
    },
    Op {
        params: &CATALOG_P,
        ..op!(Write "horoshop_admin_settings_catalog", "Catalog settings", "Changes how the catalog and the product cards work. Without parameters it shows the values.",
        "каталог сортування сортировка залишки остатки подарунки комплекти опт порівняння", [], catalog)
    },
    Op {
        params: &BRAND_P,
        ..op!(Write "horoshop_admin_settings_brand", "Store name and texts", "Changes the name, the slogan, the text about the store, the time zone. Without parameters it shows the values.",
        "назва название магазину слоган копірайт часовий пояс про магазин модерація відгуків", [], brand)
    },
    Op {
        params: &INFO_P,
        ..op!(Write "horoshop_admin_store_info_set", "Address, hours and product tabs", "Changes the address, the working hours and the tabs of the product page: delivery, payment, return, warranty.",
        "адреса адрес графік график роботи вкладки товару доставка оплата повернення гарантія", [], info)
    },
    Op {
        params: &SOCIAL_P,
        ..op!(Write "horoshop_admin_settings_social_auth", "Sign-in with social networks", "Turns the sign-in buttons on or off. Without parameters it shows the values.",
        "вхід через google facebook авторизація соцмережі", [], social)
    },
    Op {
        params: &TRACKING_P,
        ..op!(Write "horoshop_admin_settings_tracking", "Scripts of the store", "Changes the code that stands on every page. A new value replaces the whole text. Without parameters it shows the values.",
        "скрипти скрипты код head body аналітика gtm віджет", [], tracking)
    },
    op!(Read "horoshop_admin_prro_get", "Fiscal receipts: read", "The settings of Checkbox (ПРРО). Keys are hidden.", "прро чек checkbox фіскалізація касса", [], prro_get),
    Op {
        params: &FISCAL_P,
        ..op!(Write "horoshop_admin_prro_set", "Fiscal receipts: change", "Changes the settings of Checkbox (ПРРО). Keys never come back in the answer.",
        "прро чек checkbox фіскалізація касса", [], prro_set)
    },
];

pub mod seo {
    use super::*;
    const GROUP: &str = "seo";

    pub const OPS: &[Op] = &[
        op!(Read "horoshop_admin_seo_settings_get", "SEO switches: read", "Pagination, canonical and breadcrumbs.", "seo пагінація canonical noindex хлібні крошки", [], seo_get),
        Op {
            params: &SEO_P,
            ..op!(Write "horoshop_admin_seo_settings_set", "SEO switches: change", "Changes the pagination, the canonical and the breadcrumbs of the whole store.",
            "seo пагінація canonical noindex хлібні крошки", [], seo_set)
        },
    ];
}

impl Setting {
    /// The name of the field on the page.
    fn name(&self, lang: u8) -> String {
        if self.kind == Words { format!("extra[i18n][{lang}][{}]", self.field) } else { self.field.into() }
    }

    fn read(&self, f: &Form, lang: u8) -> Value {
        let name = self.name(lang);
        let Some(v) = f.show(&name).filter(|_| f.knows(&name)) else { return Value::Null };
        match self.kind {
            Switch => json!(v == "1"),
            Int => v.parse::<i64>().map_or(json!(v), |n| json!(n)),
            Secret => json!(if v.is_empty() { String::new() } else { masked(&v) }),
            Choice => json!({ "value": v, "label": f.label(&name) }),
            Text | Words => json!(v),
        }
    }
}

fn page(url: &str) -> Target {
    Target { url: Some(url.into()), id: "1".into(), ..Target::default() }
}

/// The language of the texts: the asked one or the main one of the store.
pub async fn language(c: &Ctx, a: &Args) -> Result<(&'static str, u8)> {
    if let Some(l) = a.str("lang") {
        let id = lang_index(l)?;
        return Ok((crate::schema::lang_name(id), id));
    }
    let all = c.admin().languages().await?;
    Ok(all.iter().find(|l| l.main).or(all.first()).map_or(("ua", 3), |l| (l.code, l.id)))
}

fn show(f: &Form, list: &[Setting], lang: u8) -> Map<String, Value> {
    list.iter().map(|s| (s.key.to_string(), s.read(f, lang))).collect()
}

/// A choice by its value or by its label.
fn choice(f: &Form, s: &Setting, name: &str, v: &str) -> Result<String> {
    let Some(list) = f.select_of(name) else { return Ok(v.into()) };
    let low = v.trim().to_lowercase();
    if let Some(o) = list.options.iter().find(|o| o.value == v).or_else(|| list.options.iter().find(|o| o.label.trim().to_lowercase() == low)) {
        return Ok(o.value.clone());
    }
    let all: Vec<String> = list.options.iter().take(60).map(|o| format!("{} = {}", o.value, o.label.trim())).collect();
    Err(bad_args(format!("{}: there is no choice «{v}»", s.key)).hint(format!("Choices: {}", all.join(", "))))
}

/// Shows the settings when the call has no values, changes them when it has.
async fn section(c: &Ctx, a: &Args, url: &str, list: &'static [Setting]) -> Result<Value> {
    let (code, lang) = language(c, a).await?;
    let asked: Vec<&Setting> = list.iter().filter(|s| a.has(s.key)).collect();
    if asked.is_empty() {
        let f = c.admin().form(&page(url)).await?;
        return Ok(json!({ "lang": code, "values": show(&f, list, lang) }));
    }
    let mut e = Edit::default();
    let choices = if asked.iter().any(|s| s.kind == Choice) { Some(c.admin().form(&page(url)).await?) } else { None };
    for s in &asked {
        let name = s.name(lang);
        let v = text_of(&a.0[s.key]);
        if s.kind == Secret && v.contains("••••") {
            return Err(bad_args(format!("{} has a mask instead of a value", s.key)).hint("Leave it out, then the store keeps the key"));
        }
        let v = match &choices {
            Some(f) if s.kind == Choice => choice(f, s, &name, &v)?,
            _ => v,
        };
        e.named(s.key, name, v);
    }
    let mut out = c.admin().edit(&page(url), &e, a.dry()).await?;
    hide(&mut out, list);
    if asked.iter().any(|s| s.kind == Words) {
        out["lang"] = json!(code);
        if let Some(w) = c.admin().lost_languages(&[code]).await? {
            out["warning"] = json!(w);
        }
    }
    Ok(out)
}

/// Replaces keys with a mask in the «from → to» list.
fn hide(out: &mut Value, list: &[Setting]) {
    let secret = |n: &str| list.iter().any(|s| s.key == n && s.kind == Secret);
    for change in out["changes"].as_array_mut().into_iter().flatten() {
        if change["field"].as_str().is_some_and(secret) {
            for side in ["from", "to"] {
                let v = change[side].as_str().unwrap_or("").to_string();
                change[side] = json!(if v.is_empty() { v } else { masked(&v) });
            }
        }
    }
}

async fn tracking(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, TRACKING).await
}
async fn checkout(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, CHECKOUT).await
}
async fn catalog(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, CATALOG).await
}
async fn brand(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, BRAND).await
}
async fn social(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, SOCIAL).await
}
async fn info(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, INFO).await
}
async fn prro_get(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, FISCAL).await
}
async fn prro_set(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, PAGE, FISCAL).await
}
async fn seo_get(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, SEO_PAGE, SEO).await
}
async fn seo_set(c: &Ctx, a: &Args) -> Result<Value> {
    section(c, a, SEO_PAGE, SEO).await
}

/// One row of the settings page: its label and its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    group: String,
    label: String,
    fields: Vec<String>,
}

/// Reads the rows of the page: `tr.head` opens a group, `tr.group_elems` is a setting.
fn lines(src: &str) -> Vec<Line> {
    let (mut out, mut group) = (Vec::new(), String::new());
    for t in html::tags(src).filter(|t| t.opens("tr")) {
        if t.has_class("head") {
            group = html::text(html::inner(src, &t));
        } else if t.has_class("group_elems") {
            let row = html::inner(src, &t);
            let head = html::tags(row).find(|x| x.opens("td")).map_or("", |x| html::inner(row, &x));
            let label = html::text(head.split("<span class='comment'").next().unwrap_or(head));
            let mut fields: Vec<String> = Vec::new();
            for n in Form::fragment(row).names() {
                let n = any_language(n);
                if !fields.contains(&n) {
                    fields.push(n);
                }
            }
            out.push(Line { group: group.clone(), label, fields });
        }
    }
    out
}

/// `extra[i18n][3][slogan]` → `extra[i18n][*][slogan]`.
fn any_language(name: &str) -> String {
    match name.split_once("[i18n][") {
        Some((a, b)) => format!("{a}[i18n][*]{}", b.split_once(']').map_or("", |(_, rest)| rest)),
        None => name.into(),
    }
}

async fn get(c: &Ctx, a: &Args) -> Result<Value> {
    if a.flag("catalog") {
        let one = |(section, list): &(&str, &[Setting])| {
            (section.to_string(), json!(list.iter().map(|s| (s.key.to_string(), json!(any_language(&s.name(0))))).collect::<Map<_, _>>()))
        };
        return Ok(Value::Object(SECTIONS.iter().map(one).collect()));
    }
    let (code, lang) = language(c, a).await?;
    if a.flag("index") || a.has("search") {
        return search(c, a.str("search").unwrap_or(""), lang).await;
    }
    let f = c.admin().form(&page(PAGE)).await?;
    let (keys, fields) = (a.strs("keys"), a.strs("fields"));
    if keys.is_empty() && fields.is_empty() {
        let wanted = SECTIONS.iter().filter(|(n, _)| a.str("section").is_none_or(|s| s == *n));
        let values: Map<String, Value> = wanted.map(|(n, list)| (n.to_string(), Value::Object(show(&f, list, lang)))).collect();
        return Ok(json!({ "lang": code, "values": values }));
    }
    let mut values = Map::new();
    let mut unknown = Vec::new();
    for k in &keys {
        match SECTIONS.iter().flat_map(|(_, l)| l.iter()).find(|s| s.key.eq_ignore_ascii_case(k)) {
            Some(s) => values.insert(s.key.into(), s.read(&f, lang)).map_or((), |_| ()),
            None => unknown.push(k.clone()),
        }
    }
    for n in &fields {
        let name = n.replace("[*]", &format!("[{lang}]"));
        match f.show(&name).filter(|_| f.knows(&name)) {
            Some(v) => values.insert(n.clone(), json!(if is_secret(&name) && !v.is_empty() { masked(&v) } else { v })).map_or((), |_| ()),
            None => unknown.push(n.clone()),
        }
    }
    let mut out = json!({ "lang": code, "values": values });
    if !unknown.is_empty() {
        out["unknown"] = json!(unknown);
        out["hint"] = json!("search finds a setting by a word from the page");
    }
    Ok(out)
}

/// The settings page as a list. With words it gives the values too.
async fn search(c: &Ctx, words: &str, lang: u8) -> Result<Value> {
    let src = c.admin().page(page(PAGE).path()).await?;
    let f = Form::parse(&src)?;
    let words = words.trim().to_lowercase();
    let mut list = lines(&src);
    let known: Vec<String> = list.iter().flat_map(|l| l.fields.clone()).collect();
    let mut rest: Vec<String> =
        f.names().into_iter().filter(|n| n.starts_with("extra[") && !n.contains("[contacts_data]")).map(any_language).filter(|n| !known.contains(n)).collect();
    rest.dedup();
    list.push(Line { group: "Fields without a label".into(), label: String::new(), fields: rest });
    let hit = |l: &Line| [&l.group, &l.label].iter().any(|t| t.to_lowercase().contains(&words)) || l.fields.iter().any(|n| n.to_lowercase().contains(&words));
    let mut rows = Vec::new();
    for l in list.iter().filter(|l| hit(l)) {
        for n in l.fields.iter().filter(|n| l.fields.len() == 1 || words.is_empty() || !l.label.is_empty() || n.to_lowercase().contains(&words)) {
            let mut row = json!({ "field": n, "label": l.label, "group": l.group });
            if !words.is_empty() {
                let v = f.show(&n.replace("[*]", &format!("[{lang}]"))).unwrap_or_default();
                row["value"] = json!(if is_secret(n) && !v.is_empty() { masked(&v) } else { v });
            }
            rows.push(row);
        }
    }
    Ok(
        json!({ "count": rows.len(), "fields": rows, "hint": "Change them with horoshop_admin_record_save, entity site_settings, id 1. [*] is the language: 3 ua, 1 ru, 4 en, 5 pl, 6 ro" }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_reads_as_its_kind() {
        let f = Form::parse(
            r#"<form name=editDoc><input type=hidden name="extra[order_show_email]" value=0><input type=checkbox name="extra[order_show_email]" value=1 checked>
            <input name="extra[i18n][3][slogan]" value="Так"><input name="extra[currency_round_to]" value=2><input name="extra[checkbox_password]" value="abc">
            <select name="extra[timezone]"><option value=1>Лондон<option value=2 selected>Київ</select></form>"#,
        )
        .unwrap();
        let read = |list: &[Setting], key: &str| list.iter().find(|s| s.key == key).unwrap().read(&f, 3);
        assert_eq!(read(CHECKOUT, "showEmail"), true);
        assert_eq!(read(CHECKOUT, "requireEmail"), Value::Null);
        assert_eq!(read(BRAND, "slogan"), "Так");
        assert_eq!(read(CATALOG, "currencyRoundTo"), 2);
        assert_eq!(read(BRAND, "timezone"), json!({"value":"2","label":"Київ"}));
        assert_eq!(read(FISCAL, "password"), "•••• (3 characters)");
        let zone = BRAND.iter().find(|s| s.key == "timezone").unwrap();
        assert_eq!(choice(&f, zone, "extra[timezone]", "лондон").unwrap(), "1");
        assert!(choice(&f, zone, "extra[timezone]", "9").unwrap_err().hint.unwrap().contains("2 = Київ"));
    }

    #[test]
    fn the_page_gives_labels_and_groups() {
        let src = r#"<table><tr class='head'><td><a class='cascade'>Замовлення</a></td></tr><tr></tr>
            <tr class='group_elems p_x'><td class='td1'><div>Пошта<span class='comment'>довго</span></div></td><td><input type=hidden name='extra[a]'><input type=checkbox name='extra[a]' value=1></td></tr>
            <tr class='group_elems'><td>Слоган</td><td><input name='extra[i18n][3][s]'><input name='extra[i18n][1][s]'></td></tr></table>"#;
        let l = lines(src);
        assert_eq!(l[0], Line { group: "Замовлення".into(), label: "Пошта".into(), fields: vec!["extra[a]".into()] });
        assert_eq!(l[1].fields, ["extra[i18n][*][s]"]);
    }

    #[test]
    fn keys_stay_out_of_the_plan() {
        let mut v = json!({"changes":[{"field":"password","from":"","to":"secret"},{"field":"footer","from":"a","to":"b"}]});
        hide(&mut v, FISCAL);
        assert_eq!(v["changes"][0], json!({"field":"password","from":"","to":"•••• (6 characters)"}));
        assert_eq!(v["changes"][1]["to"], "b");
    }
}
