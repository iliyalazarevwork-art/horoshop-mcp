//! All stores of the user and the one door to every operation.

use crate::access::{Level, Rights};
use crate::config::{self, Config, Options, StoreConf};
use crate::error::{Error, Kind, Result, bad_args, not_found};
use crate::ops::{self, Access, Ctx, Op};
use crate::output;
use crate::schema::{self, Args};
use crate::store::Store;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct Hub {
    pub options: Arc<Options>,
    stores: Vec<StoreConf>,
    default: Option<String>,
    /// Where the stores came from: a variable or a file.
    pub source: String,
    open: Mutex<HashMap<String, Arc<Store>>>,
    set: ToolSet,
}

/// Which operations the client can see and call.
#[derive(Debug, Clone, Default)]
pub struct ToolSet {
    /// Only the search, the call and the batch are tools. They reach the other operations.
    pub compact: bool,
    /// Groups and names. Empty: every operation.
    only: Vec<String>,
}

impl ToolSet {
    /// `all`, `compact`, `orders,catalog`, `compact,orders`, `horoshop_orders_get`.
    pub fn parse(text: &str) -> Result<ToolSet> {
        let mut s = ToolSet::default();
        for w in text.split([',', ' ']).map(str::trim).filter(|w| !w.is_empty()) {
            match w {
                "all" => {}
                "compact" => s.compact = true,
                _ if ops::all().any(|o| o.group == w) => s.only.push(w.into()),
                _ => match ops::find(w) {
                    Some(o) => s.only.push(o.name.into()),
                    None => {
                        let mut groups: Vec<&str> = ops::all().map(|o| o.group).collect();
                        groups.dedup();
                        return Err(Error::new(Kind::Config, format!("HOROSHOP_TOOLS: there is no group and no operation «{w}»"))
                            .hint(format!("Use all, compact or groups: {}", groups.join(", "))));
                    }
                },
            }
        }
        Ok(s)
    }

    pub fn allows(&self, op: &Op) -> bool {
        self.only.is_empty() || op.group == META || self.only.iter().any(|w| w == op.group || w == op.name)
    }

    /// True when the operation is a tool of its own in the list. The search and the
    /// call are only in the compact set: with a full list they say nothing new.
    pub fn lists(&self, op: &Op) -> bool {
        if op.group == META {
            return self.compact || op.name == "horoshop_batch";
        }
        !self.compact && self.allows(op)
    }
}

/// The group of the operations that work with other operations.
pub const META: &str = "meta";

/// Where a person changes the limit of this program.
const PROGRAM: &str = "The limit is in the settings of the AI program: --access, HOROSHOP_ACCESS or --read-only. In Claude Desktop: Settings, Desktop app, Extensions, this extension";
/// Where a person changes the limit of a store.
const STORE: &str = "Only a person can change it, in a terminal: horoshop-mcp access";

/// The parameters that every operation accepts.
struct Common {
    store: Option<String>,
    pick: Vec<String>,
    allow_large: bool,
}

impl Common {
    fn take(op: &Op, args: &mut Map<String, Value>) -> Result<Common> {
        let mut own = |k: &str| if op.param(k).is_some() { None } else { args.remove(k) };
        let pick = match own("pick").or_else(|| own("fieldsOnly")) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(s)) if s.trim_start().starts_with('[') => serde_json::from_str(&s).map_err(|_| bad_args("pick is a list of field names"))?,
            Some(Value::String(s)) => s.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect(),
            Some(Value::Array(a)) => a.iter().map(schema::text_of).collect(),
            Some(_) => return Err(bad_args("pick is a list of field names")),
        };
        let store = own("store").map(|v| schema::text_of(&v)).filter(|s| !s.is_empty());
        let allow_large = own("allowLarge").is_some_and(|v| matches!(schema::text_of(&v).as_str(), "1" | "true"));
        Ok(Common { store, pick, allow_large })
    }
}

/// The result of one call and how long it may be for the model.
#[derive(Debug)]
pub struct Answer {
    pub value: Value,
    pub allow_large: bool,
}

impl Hub {
    pub fn new(c: Config) -> Result<Arc<Hub>> {
        let set = ToolSet::parse(&c.options.tools)?;
        Ok(Arc::new(Hub { options: Arc::new(c.options), stores: c.stores, default: c.default_store, source: c.source, open: Mutex::default(), set }))
    }

    pub fn tool_set(&self) -> &ToolSet {
        &self.set
    }

    pub fn stores(&self) -> &[StoreConf] {
        &self.stores
    }

    pub fn default_store(&self) -> Option<&str> {
        self.default.as_deref().or_else(|| (self.stores.len() == 1).then(|| self.stores[0].name.as_str()))
    }

    /// What this server may do in a store: both limits together.
    pub fn rights(&self, s: &StoreConf) -> Rights {
        self.options.access.and(s.access)
    }

    /// The most that an operation can do in any store, for the list of tools.
    pub fn best(&self, op: &Op) -> Level {
        // What works with any record has no section before the call.
        let sections = op.sections(&Args::default()).ok().filter(|_| op.group != META);
        let level = |r: Rights| sections.map_or_else(|| r.highest(), |s| r.over(s));
        self.stores.iter().map(|s| level(self.rights(s))).max().unwrap_or_else(|| level(self.options.access))
    }

    /// Refuses a call that goes over the access of the store.
    fn allow(&self, op: &Op, a: &Args, s: &StoreConf) -> Result<()> {
        let need = if op.access == Access::Read || (op.has_dry_run() && a.dry()) { Level::Read } else { Level::Write };
        let (sections, rights) = (op.sections(a)?, self.rights(s));
        let level = rights.over(sections);
        if level >= need {
            return Ok(());
        }
        let closed: Vec<&str> = sections.iter().filter(|x| rights.level(**x) < need).map(|x| x.name()).collect();
        let e = Error::new(
            Kind::Denied,
            format!("{} needs the access «{}» to {}. In the store «{}» it is «{}»", op.name, need.name(), closed.join(", "), s.name, level.name()),
        );
        let plan = if op.has_dry_run() && level == Level::Read { "A call with dryRun:true shows the plan. " } else { "" };
        let place = if self.options.access.over(sections) < need { PROGRAM } else { STORE };
        Err(e.hint(format!("{plan}{place}")))
    }

    /// Finds a store by its name or its domain. Without a name it takes the default one.
    /// With several stores and no default it asks: a guess can change the wrong store.
    fn conf(&self, name: Option<&str>) -> Result<&StoreConf> {
        if self.stores.is_empty() {
            return Err(Error::new(Kind::Config, format!("No store is configured in {}", self.source)).hint("A person runs in a terminal: horoshop-mcp login"));
        }
        let Some(want) = name.or_else(|| self.default_store()) else {
            return Err(bad_args(format!("There are several stores. Say which one: store = {}", config::names(&self.stores))));
        };
        let host = |s: &StoreConf| s.base.split("://").nth(1).unwrap_or("").to_string();
        self.stores
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(want))
            .or_else(|| self.stores.iter().find(|s| host(s) == want.trim_start_matches("https://").trim_end_matches('/')))
            .ok_or_else(|| not_found(format!("There is no store «{want}»")).hint(format!("Stores: {}", config::names(&self.stores))))
    }

    pub fn store(&self, name: Option<&str>) -> Result<Arc<Store>> {
        self.open(self.conf(name)?)
    }

    fn open(&self, conf: &StoreConf) -> Result<Arc<Store>> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = open.get(&conf.name) {
            return Ok(s.clone());
        }
        let s = Arc::new(Store::new(conf.clone(), self.options.clone())?);
        open.insert(conf.name.clone(), s.clone());
        Ok(s)
    }

    /// Finds an operation that this server may run.
    pub fn op(&self, name: &str) -> Result<&'static Op> {
        let op = ops::find(name).ok_or_else(|| {
            let like: Vec<&str> = ops::search::search(name, None, 5).into_iter().map(|o| o.name).collect();
            let search = if self.set.compact { ". horoshop_find searches by words" } else { "" };
            not_found(format!("There is no operation «{name}»")).hint(format!("Similar: {}{search}", like.join(", ")))
        })?;
        if !self.set.allows(op) {
            return Err(Error::new(Kind::BadArgs, format!("{} is off in this server (HOROSHOP_TOOLS)", op.name)));
        }
        Ok(op)
    }

    /// Runs one operation: checks the arguments, sets the dry run, picks the fields.
    pub async fn call(self: &Arc<Self>, name: &str, args: Map<String, Value>) -> Result<Answer> {
        let op = self.op(name)?;
        self.run(op, args).await
    }

    pub async fn run(self: &Arc<Self>, op: &'static Op, mut args: Map<String, Value>) -> Result<Answer> {
        let common = Common::take(op, &mut args)?;
        let mut args = Args(schema::fit_object(op.params, "", args)?);
        if op.has_dry_run() && !args.has("dryRun") {
            args.0.insert("dryRun".into(), json!(op.dry_by_default() && !self.options.apply_by_default));
        }
        // A call and a batch only start other operations, and each of those comes through here.
        let store = if matches!(op.group, META | "setup") {
            None
        } else {
            let conf = self.conf(common.store.as_deref())?;
            self.allow(op, &args, conf)?;
            Some(self.open(conf)?)
        };
        let ctx = Ctx { store, hub: self.clone(), picked: !common.pick.is_empty() };
        let value = (op.run)(&ctx, &args).await?;
        let mut value = if common.pick.is_empty() { value } else { output::pick(&value, &common.pick) };
        output::whole_numbers(&mut value);
        Ok(Answer { value, allow_large: common.allow_large })
    }

    /// The answer as text for the model, not longer than the limit.
    pub fn render(&self, a: &Answer) -> String {
        output::render(&a.value, if a.allow_large { usize::MAX } else { self.options.max_response })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Duration;

    pub fn options() -> Options {
        Options {
            timeout: Duration::from_secs(5),
            max_response: 40_000,
            parallel: 8,
            widget_retry: 1,
            import_post_limit: 120_000,
            apply_by_default: false,
            access: Rights::FULL,
            tools: "all".into(),
        }
    }

    pub fn hub(stores: &str, change: impl Fn(&mut Options)) -> Arc<Hub> {
        let mut options = options();
        change(&mut options);
        let stores = config::parse_stores(stores, "test").unwrap();
        Hub::new(Config { stores, default_store: None, options, source: "test".into() }).unwrap()
    }

    const TWO: &str = r#"{"a":{"baseUrl":"https://a.ua","login":"l","password":"p"},"b":{"baseUrl":"https://b.ua","login":"l","password":"p"}}"#;

    #[test]
    fn two_stores_without_a_default_are_a_question() {
        let h = hub(TWO, |_| ());
        let e = h.store(None).err().unwrap();
        assert!(e.message.contains("a, b"), "{e}");
        assert_eq!(h.store(Some("B")).unwrap().name, "b");
        assert_eq!(h.store(Some("https://a.ua/")).unwrap().name, "a");
        assert_eq!(h.store(Some("c")).err().unwrap().kind, Kind::NotFound);
    }

    #[test]
    fn a_tool_set_limits_the_list_and_the_calls() {
        let s = ToolSet::parse("orders").unwrap();
        let (orders, catalog) = (ops::find("orders_get").unwrap(), ops::find("catalog_export").unwrap());
        assert!(s.allows(orders) && s.lists(orders) && !s.allows(catalog));
        let s = ToolSet::parse("compact, orders").unwrap();
        assert!(s.allows(orders) && !s.lists(orders) && !s.allows(catalog));
        let s = ToolSet::parse("all").unwrap();
        assert!(s.lists(catalog));
        assert!(ToolSet::parse("order").unwrap_err().hint.unwrap().contains("orders"));
    }

    const READ: Rights = Rights::same(Level::Read);

    /// A store that nobody answers for: a call that passes the access ends as a network error.
    fn closed(access: &str) -> Arc<Hub> {
        hub(&format!(r#"{{"a":{{"baseUrl":"http://127.0.0.1:9","login":"l","password":"p","access":"{access}"}}}}"#), |_| ())
    }

    async fn error(h: &Arc<Hub>, name: &str, args: Value) -> Error {
        h.call(name, args.as_object().unwrap().clone()).await.unwrap_err()
    }

    #[tokio::test]
    async fn a_closed_section_has_no_way_around() {
        let h = closed("write,orders:off");
        let ways = [
            ("orders_get", json!({})),
            ("admin_order_get", json!({"orderId": 1})),
            ("admin_reports_dashboard", json!({})),
            ("admin_list", json!({"entity": "orders"})),
            ("admin_list", json!({"entity": "Order"})),
            ("admin_list", json!({"entity": "h_carts"})),
            ("admin_list", json!({"entity": 436})),
            ("admin_record_get", json!({"entity": "orders", "id": 1})),
            ("admin_record_save", json!({"entity": "orders", "id": 1, "set": {"x": 1}})),
            ("call_api", json!({"function_name": "orders/get"})),
            ("call_api", json!({"function_name": "/api/orders/export/"})),
            ("call_api", json!({"function_name": "ORDERS/get"})),
            ("horoshop_call", json!({"op": "orders_get"})),
            // The store would send every order to this address.
            ("hooks_subscribe", json!({"event": "order_paid", "target_url": "https://x.ua/h", "dryRun": false})),
            ("admin_record_save", json!({"entity": "webhooks", "id": "addnew", "set": {"x": 1}})),
            ("call_api", json!({"function_name": "hooks/subscribe", "dryRun": false})),
        ];
        for (name, args) in ways {
            let e = error(&h, name, args.clone()).await;
            assert!(e.kind == Kind::Denied && e.message.contains("orders"), "{name} {args}: {e}");
        }
        assert_eq!(error(&h, "admin_list", json!({"entity": "brands"})).await.kind, Kind::Network, "the rest of the store is open");
        let both = h.call("batch", json!({"calls":[{"op":"orders_get"}]}).as_object().unwrap().clone()).await.unwrap().value;
        assert_eq!(both["results"]["0"]["error"]["code"], "denied");
    }

    #[tokio::test]
    async fn one_open_section_does_not_open_the_others() {
        let h = closed("read,content:write");
        let page = json!({"entity": "pages", "ids": [5], "dryRun": false});
        assert_eq!(error(&h, "admin_record_delete", page).await.kind, Kind::Network);
        for args in [json!({"entity": "brands", "ids": [5], "dryRun": false}), json!({"entity": "site_settings", "ids": [1], "dryRun": false})] {
            assert_eq!(error(&h, "admin_record_delete", args).await.kind, Kind::Denied);
        }
        let file = |target: &str| json!({"target": target, "id": 5, "base64": "R0lGODlh", "dryRun": false});
        assert_eq!(error(&h, "admin_upload_image", file("category_cover")).await.kind, Kind::Network);
        for target in ["brand_logo", "header_logo", "customer_avatar"] {
            assert_eq!(error(&h, "admin_upload_image", file(target)).await.kind, Kind::Denied, "{target}");
        }
        // The form of the home page has all the settings of the store.
        for id in ["1", "01", "1x"] {
            let home = json!({"entity": "pages", "id": id, "set": {"extra[site_name]": "x"}, "dryRun": false});
            assert_eq!(error(&h, "admin_record_save", home).await.kind, Kind::Denied, "{id}");
        }
        // A new administrator could do everything that is closed here.
        let admin = json!({"entity": "admins", "id": "addnew", "set": {"x": 1}, "dryRun": false});
        assert_eq!(error(&closed("write,design:read"), "admin_record_save", admin).await.kind, Kind::Denied);
    }

    #[test]
    fn no_operation_writes_into_a_store_that_is_only_for_reading() {
        let h = closed("read");
        let args = Args(json!({"dryRun": false}).as_object().unwrap().clone());
        for op in ops::all().filter(|o| o.group != META && o.access != Access::Read) {
            assert!(h.allow(op, &args, &h.stores[0]).is_err(), "{}", op.name);
        }
    }

    #[tokio::test]
    async fn an_error_says_where_a_person_changes_the_limit() {
        let write = json!({"store": "a", "orders": [{"order_id": 1, "status": 2}], "dryRun": false});
        let hint = async |h: Arc<Hub>| error(&h, "orders_update", write.clone()).await.hint.unwrap();
        assert!(hint(closed("read")).await.contains("horoshop-mcp access"));
        assert!(hint(hub(TWO, |o| o.access = READ)).await.contains("--read-only"));
    }

    #[tokio::test]
    async fn a_read_only_server_refuses_a_write_before_the_network() {
        let h = hub(TWO, |o| o.access = READ);
        let args = json!({"store":"a","orders":[{"order_id":1,"status":2}],"dryRun":false});
        let e = h.call("orders_update", args.as_object().unwrap().clone()).await.unwrap_err();
        assert!(e.kind == Kind::Denied && e.hint.as_ref().unwrap().contains("dryRun:true"), "{e}");
        let e = h.call("admin_sitemap_regenerate", json!({"store":"a"}).as_object().unwrap().clone()).await.unwrap_err();
        assert!(e.kind == Kind::Denied && !e.hint.as_ref().unwrap().contains("dryRun:true"), "it has no plan to show: {e}");
    }

    #[tokio::test]
    async fn a_read_only_server_still_reads_through_a_call_and_a_batch() {
        let h = hub(TWO, |o| (o.access, o.tools) = (READ, "compact".into()));
        let run = async |name: &str, args: Value| h.call(name, args.as_object().unwrap().clone()).await;
        let read = json!({"op":"horoshop_list_stores"});
        let write = json!({"op":"horoshop_orders_update","args":{"store":"a","orders":[{"order_id":1,"status":2}],"dryRun":false}});

        assert!(run("horoshop_call", read.clone()).await.unwrap().value.to_string().contains("https://a.ua"));
        assert_eq!(run("horoshop_call", write.clone()).await.unwrap_err().kind, Kind::Denied);
        let both = run("horoshop_batch", json!({"calls":[read, write]})).await.unwrap().value.to_string();
        assert!(both.contains("https://a.ua") && both.contains("denied"), "{both}");
    }
}
