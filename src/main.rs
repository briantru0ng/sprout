//! sprout: your own accounts in one place, read-only, on your own machine.

mod ai;
mod api;
mod categories;
mod config;
mod crypto;
mod curl;
mod date;
mod demo;
mod facts;
mod forecast;
mod goals;
mod held;
mod http;
mod json;
mod loans;
mod ollama;
mod own;
mod plaid;
mod plan;
mod report;
mod session;
mod sqlite;
mod store;
mod sync;
mod totp;
mod transfers;
mod trends;
mod worth;

use crate::sync::{App, schedule};
use crate::config::Config;
use std::net::TcpListener;
use std::process::exit;
use std::sync::Arc;
use std::env::args;
use std::thread;

/// sets everything up and serves until stopped.
fn run() -> Result<(), String> {
    let config = Config::load()?;
    let db = store::open(&config.database, &config.database_key)?;
    let words: Vec<String> = args().skip(1).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["enroll", login] => return session::enroll(&db, &config, login),
        ["unlock", login] => return session::unlock(&db, &config, login),
        _ => return Err("use sprout enroll <login> or sprout unlock <login>".into()),
    }
    let address = ("0.0.0.0", config.port);
    let listener = TcpListener::bind(address).map_err(|e| format!("port {}: {e}", config.port))?;
    println!(
        "🚀 START: listening on port {} for {}",
        config.port, config.public_url
    );
    if config.demo {
        println!("🧪 DEMO: showing made-up data. set DEMO=off for the real thing");
    } else {
        let address = plaid::redirect_uri(&config);
        println!("🔗 REDIRECT: allow {address} in plaid's dashboard");
    }
    let model = ai::chosen(&db, &config)?;
    let app = Arc::new(App::new(config, db, model));
    if app.config.demo {
        demo::prepare(&app)?;
    }
    let scheduled = Arc::clone(&app);
    thread::spawn(move || schedule(&scheduled));
    if let Some(ai) = app.ai() {
        println!("🧠 AI: using {} at {}", ai.model, ai.url);
    }
    // always there, because the settings page can turn the model on later
    let helped = Arc::clone(&app);
    thread::spawn(move || ai::work(&helped));
    http::serve(
        &listener,
        Arc::new(move |request| api::handle(&app, request)),
    )
}

fn main() {
    if let Err(error) = run() {
        eprintln!("❌ ERROR: {error}");
        exit(1);
    }
}
