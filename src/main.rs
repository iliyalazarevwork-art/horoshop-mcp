mod access;
mod admin;
mod agents;
mod api;
mod cli;
mod config;
mod connect;
mod docs;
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
#[cfg(debug_assertions)]
mod raw;
mod rules_page;
mod schema;
mod store;
mod time;
mod web;

#[tokio::main]
async fn main() {
    if let Err(e) = cli::run(std::env::args().skip(1)).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
