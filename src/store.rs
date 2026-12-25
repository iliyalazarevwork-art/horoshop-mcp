//! One store: its public API, its admin panel, its caches.

use crate::admin::Admin;
use crate::api::Api;
use crate::config::{self, Options, StoreConf};
use crate::error::Result;
use crate::memo::Memo;
use crate::net::{self, Http};
use std::path::PathBuf;
use std::sync::Arc;

pub struct Store {
    pub name: String,
    pub http: Http,
    pub api: Api,
    pub admin: Admin,
    pub opts: Arc<Options>,
    pub memo: Arc<Memo>,
    /// Tokens, sessions and snapshots of this store. Only the user can read them.
    pub dir: PathBuf,
}

impl Store {
    pub fn new(conf: StoreConf, opts: Arc<Options>) -> Result<Self> {
        let http = Http::new(net::client(opts.timeout)?, &conf.base);
        let dir = config::cache_dir().join(http.host().replace(':', "_"));
        let memo = Arc::new(Memo::new(&dir));
        Ok(Self {
            name: conf.name.clone(),
            api: Api::new(http.clone(), conf.clone(), &dir),
            admin: Admin::new(http.clone(), conf, opts.clone(), memo.clone(), &dir),
            http,
            opts,
            memo,
            dir,
        })
    }

    /// Opens the connection to the store, so that the first call does not wait for it.
    pub async fn warm_up(&self) {
        let _ = self.http.send(&net::Req::get_json("/core-api/admin/security/logged_status"), None).await;
    }
}
