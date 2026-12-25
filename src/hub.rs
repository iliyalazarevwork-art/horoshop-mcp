//! All stores of the user and the one door to every operation.

use crate::access::{Level, Rights, Section, State};
use crate::agents::{Limits, Who};
use crate::config::{self, Config, Options, StoreConf};
use crate::error::{Error, Kind, Result, bad_args, not_found};
use crate::ops::{self, Ctx, Op};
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
    limits: Mutex<Limits>,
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
/// Where a person sees every rule and opens what is closed.
const OPENS: &str = "Only a person can open it, in a terminal: horoshop-mcp agents";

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
        let limits = Mutex::new(Limits::new(c.options.access.clone(), &c.stores, c.agent, c.files));
        Ok(Arc::new(Hub { options: Arc::new(c.options), stores: c.stores, default: c.default_store, source: c.source, open: Mutex::default(), limits, set }))
    }

    pub fn tool_set(&self) -> &ToolSet {
        &self.set
    }

    /// The stores that are not closed. An agent does not see the names of the others.
    pub fn stores(&self) -> Vec<&StoreConf> {
        self.stores.iter().filter(|s| !self.rights(s).is_off()).collect()
    }

    pub fn default_store(&self) -> Option<&str> {
        let open = self.stores();
        let named = self.default.as_deref().filter(|d| open.iter().any(|s| s.name == *d));
        named.or_else(|| (open.len() == 1).then(|| open[0].name.as_str()))
    }

    fn limits(&self) -> std::sync::MutexGuard<'_, Limits> {
        self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The agent that this server works for.
    pub fn agent(&self) -> Option<String> {
        self.limits().agent().map(String::from)
    }

    /// What this server may do in a store: all the limits together. Rules that nobody can read close it.
    pub fn rights(&self, s: &StoreConf) -> Rights {
        let all = self.limits().of(&s.name).unwrap_or_else(|_| vec![(Who::Program, Rights::same(Level::OFF))]);
        all.iter().skip(1).fold(all[0].1.clone(), |sum, (_, r)| sum.and(r))
    }

    /// The most that an operation can do in any store, for the list of tools.
    pub fn state(&self, op: &Op) -> State {
        if self.stores.is_empty() {
            return self.options.access.state(op);
        }
        self.stores.iter().map(|s| self.rights(s).state(op)).max().unwrap_or(State::Closed)
    }

    /// Refuses a call that goes over a limit. Gives the level of a call that may run.
    /// `by` is the tool that starts it: a batch that may only read starts only reads.
    fn allow(&self, op: &Op, a: &Args, s: &StoreConf, by: Option<&Op>) -> Result<Level> {
        let (need, sections) = (op.needs(a), op.sections(a)?);
        let limits = self.limits().of(&s.name)?;
        let starter = |r: &Rights| by.and_then(|b| r.own(b)).unwrap_or(Level::FULL);
        let level = limits.iter().map(|(_, r)| r.of(op, sections).and(starter(r))).fold(Level::FULL, Level::and);
        if level.has(need) {
            return Ok(level);
        }
        let plan = match level {
            l if l.has(Level::READ) && op.has_dry_run() => "A call with dryRun:true shows the plan. ",
            Level::OFF | Level::READ => "",
            _ if need == Level::READ && op.has_dry_run() => "This access does not read, so there is no plan: only dryRun:false works. ",
            _ => "",
        };
        // A right that the limits do not give together is missing in one of them.
        let refuses = |(_, r): &&(Who, Rights)| !r.of(op, sections).and(starter(r)).has(need);
        let (who, r) = limits.iter().find(refuses).unwrap_or(&limits[0]);
        let why = by.filter(|_| !starter(r).has(need)).map_or_else(|| r.why(op, sections, need), |b| r.why(b, sections, need));
        Err(Error::new(Kind::Denied, format!("{who} {why}. The rule: {r}")).hint(format!("{plan}{}", who.place())))
    }

    /// What an operation may do in other sections than its own.
    pub fn level(&self, op: &Op, store: &str, sections: &[Section]) -> Level {
        let limits = self.limits().of(store).unwrap_or_else(|_| vec![(Who::Program, Rights::same(Level::OFF))]);
        limits.iter().map(|(_, r)| r.of(op, sections)).fold(Level::FULL, Level::and)
    }

    /// The refusal of an operation that learned only from the content of a call that it needs one more right.
    pub fn refusal(&self, op: &Op, store: &str, need: Level, what: &str) -> Error {
        let limits = self.limits().of(store).unwrap_or_default();
        match limits.iter().find(|(_, r)| !r.of(op, op.always()).has(need)) {
            Some((who, r)) => Error::new(Kind::Denied, format!("{what}. {who} {}. The rule: {r}", r.why(op, op.always(), need))).hint(who.place()),
            None => Error::new(Kind::Denied, format!("{what}, and this call may not {} the store", need.verb())).hint(OPENS),
        }
    }

    /// Finds a store by its name or its domain. Without a name it takes the default one.
    /// With several stores and no default it asks: a guess can change the wrong store.
    fn conf(&self, name: Option<&str>) -> Result<&StoreConf> {
        if self.stores.is_empty() {
            return Err(Error::new(Kind::Config, format!("No store is configured in {}", self.source)).hint("A person runs in a terminal: horoshop-mcp login"));
        }
        let open = config::names(self.stores());
        // With one store the refusal of the call says why it is closed.
        let Some(want) = name.or_else(|| self.default_store()).or_else(|| (self.stores.len() == 1).then(|| self.stores[0].name.as_str())) else {
            if open.is_empty() {
                return Err(Error::new(Kind::Denied, "Every store is closed for this server").hint(OPENS));
            }
            return Err(bad_args(format!("There are several stores. Say which one: store = {open}")));
        };
        let host = |s: &StoreConf| s.base.split("://").nth(1).unwrap_or("").to_string();
        self.stores
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(want))
            .or_else(|| self.stores.iter().find(|s| host(s) == want.trim_start_matches("https://").trim_end_matches('/')))
            .ok_or_else(|| not_found(format!("There is no store «{want}»")).hint(format!("Stores: {open}")))
    }

    pub fn store(&self, name: Option<&str>) -> Result<Arc<Store>> {
        self.open(self.conf(name)?)
    }

    /// The same for a call that no section limits: a closed store is closed for it too.
    pub fn open_store(&self, name: Option<&str>) -> Result<Arc<Store>> {
        let conf = self.conf(name)?;
        if self.rights(conf).is_off() {
            return Err(Error::new(Kind::Denied, format!("The store «{}» is closed for this server", conf.name)).hint(OPENS));
        }
        self.open(conf)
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
        self.run(op, args, None).await
    }

    /// `by` is the call or the batch that starts this operation.
    pub async fn run(self: &Arc<Self>, op: &'static Op, mut args: Map<String, Value>, by: Option<&'static Op>) -> Result<Answer> {
        let common = Common::take(op, &mut args)?;
        let mut args = Args(schema::fit_object(op.params, "", args)?);
        if op.has_dry_run() && !args.has("dryRun") {
            args.0.insert("dryRun".into(), json!(op.dry_by_default() && !self.options.apply_by_default));
        }
        // A call and a batch only start other operations, and each of those comes through here.
        let (store, level) = if matches!(op.group, META | "setup") {
            (None, self.own_level(op)?)
        } else {
            let conf = self.conf(common.store.as_deref())?;
            let level = self.allow(op, &args, conf, by)?;
            (Some(self.open(conf)?), level)
        };
        let ctx = Ctx { store, hub: self.clone(), picked: !common.pick.is_empty(), op, level };
        let blind = !level.has(Level::READ) && op.group != META;
        let value = match (op.run)(&ctx, &args).await {
            Ok(v) if blind => output::without_data(&v),
            Err(e) if blind => return Err(Error { details: None, ..e }),
            r => r?,
        };
        let mut value = if common.pick.is_empty() { value } else { output::pick(&value, &common.pick) };
        output::whole_numbers(&mut value);
        Ok(Answer { value, allow_large: common.allow_large })
    }

    /// The level of a tool that touches no store by itself: open when one of the stores leaves it
    /// open. What it starts has its own check in every store.
    fn own_level(&self, op: &Op) -> Result<Level> {
        let rules = || self.stores.iter().map(|s| self.rights(s).own(op).unwrap_or(Level::FULL));
        let level = if self.stores.is_empty() { self.options.access.own(op).unwrap_or(Level::FULL) } else { rules().fold(Level::OFF, Level::or) };
        if level == Level::OFF {
            return Err(Error::new(Kind::Denied, format!("{} is closed here", op.name)).hint(OPENS));
        }
        Ok(level)
    }

    /// The answer as text for the model, not longer than the limit.
    pub fn render(&self, a: &Answer) -> String {
        output::render(&a.value, if a.allow_large { usize::MAX } else { self.options.max_response })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::agents::{self, Agent};
    use crate::ops::Access;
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
        Hub::new(Config { stores, default_store: None, options, source: "test".into(), agent: None, files: [None, None] }).unwrap()
    }

    /// A server that works for an agent with this rule.
    fn agent(stores: &str, rule: &str) -> Arc<Hub> {
        let agent = agents::parse(&format!(r#"{{"bot":{rule}}}"#), "test").unwrap().pop();
        let stores = config::parse_stores(stores, "test").unwrap();
        Hub::new(Config { stores, default_store: None, options: options(), source: "test".into(), agent, files: [None, None] }).unwrap()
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

    #[test]
    fn an_operation_can_ask_what_it_may_do_in_another_section() {
        let apply = ops::find("admin_design_apply").unwrap();
        let level = |rule: &str, store: &str| agent(TWO, rule).level(apply, store, &[Section::Content]);
        assert_eq!((level(r#""full""#, "a"), level(r#""full,content:read""#, "a")), (Level::FULL, Level::READ));
        assert_eq!(level(r#""read,design:full""#, "a"), Level::READ, "a new design may not touch the banners of this store");
        assert_eq!(level(r#""full""#, "nothing"), Level::OFF, "nobody knows the limits of this store");
    }

    const READ: Rights = Rights::same(Level::READ);

    /// A store that nobody answers for: a call that passes the access ends as a network error.
    fn closed(access: &str) -> Arc<Hub> {
        hub(&format!(r#"{{"a":{{"baseUrl":"http://127.0.0.1:9","login":"l","password":"p","access":"{access}"}}}}"#), |_| ())
    }

    async fn error(h: &Arc<Hub>, name: &str, args: Value) -> Error {
        h.call(name, args.as_object().unwrap().clone()).await.unwrap_err()
    }

    #[tokio::test]
    async fn a_closed_section_has_no_way_around() {
        let h = closed("full,orders:off");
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
        let h = closed("read,content:full");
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
        assert_eq!(error(&closed("full,design:read"), "admin_record_save", admin).await.kind, Kind::Denied);
    }

    #[test]
    fn no_operation_writes_into_a_store_that_is_only_for_reading() {
        let h = closed("read");
        let args = Args(json!({"dryRun": false}).as_object().unwrap().clone());
        for op in ops::all().filter(|o| o.group != META && o.access != Access::Read) {
            assert!(h.allow(op, &args, &h.stores[0], None).is_err(), "{}", op.name);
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

    const ONE: &str = r#"{"a":{"baseUrl":"http://127.0.0.1:9","login":"l","password":"p"}}"#;

    async fn refused(h: &Arc<Hub>, name: &str, args: Value) -> bool {
        error(h, name, args).await.kind == Kind::Denied
    }

    #[tokio::test]
    async fn an_agent_does_everything_but_never_changes_an_order() {
        let h = agent(ONE, r#""full,orders:read""#);
        for (name, args) in [
            ("orders_update", json!({"orders": [{"order_id": 1, "status": 2}], "dryRun": false})),
            ("update_order_status", json!({"order_id": 1, "status_id": 2, "dryRun": false})),
            ("admin_order_update", json!({"adminId": 1, "managerComment": "x", "dryRun": false})),
            ("admin_order_delete", json!({"orderId": 1, "confirm": true, "dryRun": false})),
            ("admin_record_save", json!({"entity": "orders", "id": 1, "set": {"x": 1}, "dryRun": false})),
            ("admin_record_delete", json!({"entity": "orders", "ids": [1], "dryRun": false})),
            ("call_api", json!({"function_name": "orders/update", "dryRun": false})),
        ] {
            let e = error(&h, name, args).await;
            assert!(e.kind == Kind::Denied && e.message.contains("The agent «bot» may not") && e.message.contains("orders"), "{name}: {e}");
            assert!(e.hint.unwrap().contains("horoshop-mcp agent bot"));
        }
        for (name, args) in [("orders_get", json!({})), ("admin_record_delete", json!({"entity": "brands", "ids": [1], "dryRun": false}))] {
            assert_eq!(error(&h, name, args).await.kind, Kind::Network, "{name} is open");
        }
    }

    #[tokio::test]
    async fn one_tool_can_be_closed_and_no_tool_for_any_record_does_its_work() {
        let h = agent(ONE, r#""full,admin_order_update:off""#);
        assert!(refused(&h, "admin_order_update", json!({"adminId": 1, "managerComment": "x"})).await, "the plan is closed too");
        let e = error(&h, "admin_record_save", json!({"entity": "orders", "id": 1, "set": {"x": 1}, "dryRun": false})).await;
        assert!(e.kind == Kind::Denied && e.message.contains("horoshop_admin_order_update is limited"), "{e}");
        assert!(refused(&h, "call_api", json!({"function_name": "orders/update", "dryRun": false})).await);
        // The rest of the orders stays as it was.
        for (name, args) in [
            ("update_order_status", json!({"order_id": 1, "status_id": 2, "dryRun": false})),
            ("admin_list", json!({"entity": "orders"})),
            ("admin_record_save", json!({"entity": "brands", "id": 1, "set": {"x": 1}, "dryRun": false})),
        ] {
            assert_ne!(error(&h, name, args).await.kind, Kind::Denied, "{name}");
        }
    }

    #[tokio::test]
    async fn one_tool_can_be_the_only_open_one() {
        let h = agent(ONE, r#""off,admin_blog_*:write""#);
        let open: Vec<&str> =
            ops::all().filter(|o| !o.always().is_empty() || o.works_with_any()).filter(|o| h.state(o) == State::Works).map(|o| o.short()).collect();
        assert_eq!(open, ["call", "batch", "admin_blog_post_create", "admin_blog_post_update"]);
        assert!(refused(&h, "admin_page_get", json!({"id": 1})).await && refused(&h, "admin_record_get", json!({"entity": "blog", "id": 1})).await);
    }

    #[tokio::test]
    async fn the_level_write_changes_and_never_deletes() {
        let h = closed("write");
        for (name, args) in [
            ("admin_order_delete", json!({"orderId": 1, "confirm": true, "dryRun": false})),
            ("admin_record_delete", json!({"entity": "brands", "ids": [1], "dryRun": false})),
            ("admin_upload_image", json!({"target": "brand_logo", "id": 5, "remove": true, "dryRun": false})),
            ("catalog_process_images", json!({"removePrevImages": true, "dryRun": false})),
            ("call_api", json!({"function_name": "productSet/remove", "dryRun": false})),
            ("call_api", json!({"function_name": "hooks/unSubscribe", "dryRun": false})),
        ] {
            assert!(refused(&h, name, args.clone()).await, "{name} {args}");
        }
        for (name, args) in [
            ("admin_order_delete", json!({"orderId": 1})),
            ("catalog_process_images", json!({"dryRun": false})),
            ("call_api", json!({"function_name": "catalog/import", "dryRun": false})),
        ] {
            assert_ne!(error(&h, name, args.clone()).await.kind, Kind::Denied, "{name} {args}");
        }
    }

    #[test]
    fn a_refusal_in_the_middle_of_a_call_names_the_limit_too() {
        let refusal = |h: &Arc<Hub>| h.refusal(ops::find("catalog_import").unwrap(), &h.stores[0].name, Level::DELETE, "The old photos go away");
        let e = refusal(&agent(ONE, r#""write""#));
        assert!(e.message.contains("The agent «bot» may not delete in products") && e.hint.as_ref().unwrap().contains("agent bot"), "{e}");
        let e = refusal(&agent(ONE, r#""full""#));
        assert!(e.message.contains("this call may not delete in the store"), "a batch with less rights starts it: {e}");
    }

    #[tokio::test]
    async fn an_agent_that_only_writes_never_gets_the_data() {
        let h = agent(ONE, r#""off,orders:write-only,customers:write-only,settings:full""#);
        assert!(refused(&h, "orders_get", json!({})).await);
        let plan = error(&h, "update_order_status", json!({"order_id": 1, "status_id": 2})).await;
        assert!(plan.kind == Kind::Denied && plan.hint.as_ref().unwrap().contains("only dryRun:false works"), "{plan}");
        assert_eq!(error(&h, "update_order_status", json!({"order_id": 1, "status_id": 2, "dryRun": false})).await.kind, Kind::Network);
        // A webhook sends every order to another address, so it is a way to read them.
        let hook = json!({"event": "order_paid", "target_url": "https://x.ua/h", "dryRun": false});
        assert!(refused(&h, "hooks_subscribe", hook).await);
    }

    #[tokio::test]
    async fn a_batch_that_only_reads_starts_no_write() {
        let h = agent(ONE, r#""full,batch:read""#);
        let write = json!({"op": "update_order_status", "args": {"order_id": 1, "status_id": 2, "dryRun": false}});
        let calls = json!({"calls": [{"op": "orders_get"}, write]});
        let r = h.call("batch", calls.as_object().unwrap().clone()).await.unwrap().value;
        assert_eq!((&r["results"]["0"]["error"]["code"], &r["results"]["1"]["error"]["code"]), (&json!("network"), &json!("rejected")));
        let r = h.call("batch", json!({"calls": [write]}).as_object().unwrap().clone()).await.unwrap().value;
        assert_eq!(r["results"]["0"]["error"]["code"], "denied");
        assert!(refused(&agent(ONE, r#""full,batch:off""#), "batch", json!({"calls": [write]})).await);
    }

    #[tokio::test]
    async fn the_rule_of_a_batch_works_in_the_store_that_has_it() {
        let stores = r#"{"a":{"baseUrl":"http://127.0.0.1:9","token":"t"},"b":{"baseUrl":"http://127.0.0.1:9","token":"t"}}"#;
        let h = agent(stores, r#"{"access":"full","stores":{"a":"full,batch:read"}}"#);
        let run = async |store: &str| {
            let write = json!({"op": "update_order_status", "args": {"order_id": 1, "status_id": 2, "dryRun": false}});
            let r = h.call("batch", json!({"calls": [write], "store": store}).as_object().unwrap().clone()).await.unwrap().value;
            r["results"]["0"]["error"].clone()
        };
        let (a, b) = (run("a").await, run("b").await);
        assert!(a["code"] == "denied" && a["message"].as_str().unwrap().contains("may not make changes with horoshop_batch"), "{a}");
        assert_eq!(b["code"], "network");
    }

    #[tokio::test]
    async fn the_lowest_of_the_store_the_agent_and_the_program_wins() {
        let stores = r#"{"a":{"baseUrl":"http://127.0.0.1:9","token":"t","access":"write,products:read"}}"#;
        let h = agent(stores, r#""read,products:full,content:write""#);
        assert_eq!(h.rights(&h.stores[0]).to_string(), "read,content:write");
        let price = json!({"items": [{"article": "x", "price": 1}], "dryRun": false});
        let e = error(&h, "admin_products_price_set", price).await;
        assert!(e.message.contains("An AI in the store «a» may not change products"), "{e}");
    }

    #[tokio::test]
    async fn an_agent_sees_only_its_stores() {
        let h = agent(TWO, r#"{"access":"off","stores":{"b":"read"}}"#);
        assert_eq!((h.stores().len(), h.default_store()), (1, Some("b")));
        let list = h.call("list_stores", Map::new()).await.unwrap().value.to_string();
        assert!(list.contains("https://b.ua") && !list.contains("https://a.ua"), "{list}");
        assert!(refused(&h, "orders_get", json!({"store": "a"})).await && refused(&h, "check_auth", json!({"store": "a"})).await);
        assert!(refused(&agent(TWO, r#""off""#), "orders_get", json!({})).await, "nothing is open");
    }

    #[tokio::test]
    async fn a_new_rule_works_from_the_next_call_and_a_broken_file_closes_the_store() {
        let dir = std::env::temp_dir().join(format!("horoshop-mcp-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("agents.json");
        // The time of the file decides, and two writes can come in one tick of the clock.
        let write = |text: &str, age: u64| {
            std::fs::write(&path, text).unwrap();
            // Windows changes the time only of a file that is open for writing.
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(age)).unwrap();
        };
        write(r#"{"bot":"read"}"#, 30);
        let stores = config::parse_stores(ONE, "test").unwrap();
        let bot = agents::find(&path, "bot").unwrap();
        assert_eq!(bot, Agent { name: "bot".into(), access: READ, stores: Vec::new() });
        let h =
            Hub::new(Config { stores, default_store: None, options: options(), source: "test".into(), agent: Some(bot), files: [None, Some(path.clone())] })
                .unwrap();
        let kind = async || error(&h, "orders_get", json!({})).await.kind;
        assert_eq!(kind().await, Kind::Network);
        write(r#"{"bot":"read,orders:off"}"#, 20);
        assert_eq!(kind().await, Kind::Denied);
        write(r#"{"bot":"#, 15);
        assert_eq!(kind().await, Kind::Config, "nobody can read the rule, so nothing works");
        write(r#"{"bot":"read"}"#, 10);
        assert_eq!(kind().await, Kind::Network);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(kind().await, Kind::Config, "the agent is gone");
    }
}
