//! A probe for development, only in the debug build: any request to the store by hand.

use crate::admin::grid;
use crate::admin::list::Query;
use crate::config::Config;
use crate::error::Result;
use crate::net::Req;
use crate::store::Store;
use reqwest::Method;
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;

/// A probe for development: `raw GET /path`, `raw POST /path k=v k=v`, `raw JSON /path '{…}'`, `raw API func '{…}'`.
pub async fn run(conf: &Config, a: &[String]) -> Result<()> {
    let s = Store::new(conf.stores[0].clone(), Arc::new(conf.options.clone()))?;
    let (method, path) = (a[0].as_str(), a[1].clone());
    if method == "LIST" {
        for _ in 0..2 {
            let t = Instant::now();
            let mut q = Query::all(path.parse().expect("handler"));
            q.limit = a.get(2).and_then(|l| l.parse().ok());
            if let Some((c, v)) = a.get(3).and_then(|f| f.split_once('=')) {
                q = q.text(c, v);
            }
            let l = s.admin.list(&q).await?;
            eprintln!("rows {} of {}, missing {}, {:?}", l.rows.len(), l.total, l.missing, t.elapsed());
            if a.len() > 4 {
                println!("{}", serde_json::to_string_pretty(&grid::to_json(&l.rows, &l.headers)).unwrap());
                println!("{:?}", l.columns);
            }
        }
        return Ok(());
    }
    let body = |i: usize| serde_json::from_str::<Value>(a.get(i).map_or("{}", String::as_str)).expect("JSON");
    let t = Instant::now();
    if method == "API" {
        let r = s.api.call(&path, body(2)).await?;
        eprintln!("{} in {:?}", r.status, t.elapsed());
        println!("{}", r.response);
        return Ok(());
    }
    let req = match method {
        "GET" => Req::get(path),
        "PROBE" => Req::get(path).follow(false),
        "JSON" => Req::post_json(path, &body(2)),
        "PUT" => Req::json(Method::PUT, path, &body(2)),
        _ => {
            let f: Vec<(String, String)> = a[2..].iter().filter_map(|x| x.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect();
            let mut r = Req::post_form(path, &f);
            if method == "CSRF" {
                r = r.header("x-csrf-token", s.admin.csrf().await?);
            }
            r
        }
    };
    let r = s.admin.send(req).await?;
    eprintln!("HTTP {} {} bytes in {:?} {}", r.status, r.body.len(), t.elapsed(), r.location().unwrap_or(""));
    println!("{}", r.text());
    Ok(())
}
