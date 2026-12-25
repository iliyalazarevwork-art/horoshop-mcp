mod admin;
mod api;
mod config;
mod entities;
mod error;
mod html;
mod hub;
mod login;
mod mcp;
mod memo;
mod net;
mod ops;
mod output;
mod schema;
mod store;
mod time;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("login") => login::run(args.get(1).map(String::as_str), args.get(2).map(String::as_str)).await,
        #[cfg(debug_assertions)]
        Some("raw") => raw(&args[1..]).await,
        Some("call") => call(&args[1..]).await,
        _ => match config::Config::load().and_then(hub::Hub::new) {
            Ok(h) => mcp::serve(h).await.map_err(|e| error::internal(e.to_string())),
            Err(e) => Err(e),
        },
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// `call <operation> '<arguments as JSON>'`: runs one operation from a terminal.
async fn call(a: &[String]) -> error::Result<()> {
    let hub = hub::Hub::new(config::Config::load()?)?;
    let name = a.first().ok_or_else(|| error::bad_args("Which operation? horoshop-mcp call orders_get '{\"limit\":1}'"))?;
    let args = match a.get(1) {
        Some(t) => serde_json::from_str(t).map_err(|e| error::bad_args(format!("The arguments are not JSON: {e}")))?,
        None => serde_json::Map::new(),
    };
    let r = hub.call(name, args).await?;
    println!("{}", hub.render(&r));
    Ok(())
}

/// A probe for development: `raw GET /path`, `raw POST /path k=v k=v`, `raw JSON /path '{…}'`, `raw API func '{…}'`.
#[cfg(debug_assertions)]
async fn raw(a: &[String]) -> error::Result<()> {
    use net::Req;
    let conf = config::Config::load()?;
    let s = store::Store::new(conf.stores[0].clone(), std::sync::Arc::new(conf.options))?;
    let (method, path) = (a[0].as_str(), a[1].clone());
    if method == "LIST" {
        use admin::list::Query;
        for _ in 0..2 {
            let t = std::time::Instant::now();
            let mut q = Query::all(path.parse().expect("handler"));
            q.limit = a.get(2).and_then(|l| l.parse().ok());
            if let Some((c, v)) = a.get(3).and_then(|f| f.split_once('=')) {
                q = q.text(c, v);
            }
            let l = s.admin.list(&q).await?;
            eprintln!("rows {} of {}, missing {}, {:?}", l.rows.len(), l.total, l.missing, t.elapsed());
            if a.len() > 4 {
                println!("{}", serde_json::to_string_pretty(&admin::grid::to_json(&l.rows, &l.headers)).unwrap());
                println!("{:?}", l.columns);
            }
        }
        return Ok(());
    }
    let body = |i: usize| serde_json::from_str::<serde_json::Value>(a.get(i).map_or("{}", String::as_str)).expect("JSON");
    let t = std::time::Instant::now();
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
        "PUT" => Req::json(reqwest::Method::PUT, path, &body(2)),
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
