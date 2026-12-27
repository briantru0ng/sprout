//! settings from the environment, checked once at startup.

use crate::crypto::{Key, derive, parse_key};
use crate::ollama::{MODEL, Ollama};
use std::env::var;
use std::path::Path;

/// everything the app needs to run.
pub struct Config {
    /// encrypts bank tokens and authenticator secrets
    pub token_key: Key,
    /// encrypts the database file
    pub database_key: Key,
    /// made-up data only: no plaid, no tailscale, and a database of its own
    pub demo: bool,
    pub port: u16,
    pub database: String,
    /// where the browser reaches the app, with no trailing slash
    pub public_url: String,
    /// the host part of `public_url`
    pub public_host: String,
    /// tailscale logins that may use the app, lowercase
    pub logins: Vec<String>,
    /// minutes after local midnight
    pub sync_minute: i64,
    pub plaid_url: String,
    pub plaid_client: String,
    pub plaid_secret: String,
    /// the local model named in `.env`. the settings page can replace it
    pub ai: Option<Ollama>,
}

/// reads a required variable.
fn need(name: &str) -> Result<String, String> {
    match var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        _ => Err(format!("{name} is not set, run ./setup.sh")),
    }
}

/// reads a variable with a fallback.
fn or(name: &str, fallback: &str) -> String {
    need(name).unwrap_or_else(|_| fallback.to_string())
}

/// the address and host of the app. plain http is only for looking at the demo on this machine.
fn parse_address(text: &str, demo: bool) -> Option<(String, String)> {
    let url = text.trim_end_matches('/').to_lowercase();
    let local = |url: &str| {
        let host = url.strip_prefix("http://")?;
        let port = host.strip_prefix("localhost")?;
        let port_ok = port.is_empty()
            || port
                .strip_prefix(':')
                .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
        port_ok.then(|| host.to_string())
    };
    let host = match url.strip_prefix("https://") {
        // the address goes into a security header, so nothing that could end a rule early
        Some(host) => (!host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b)))
        .then(|| host.to_string()),
        None if demo => local(&url),
        None => None,
    }?;
    Some((url, host))
}

/// the database file. one from when the app was called stash stays in use under its old name,
/// because starting a new one beside it would look like lost history.
fn database_path(folder: &str, file: &str) -> String {
    let [new, old] = ["sprout", "stash"].map(|app| format!("{folder}/{app}-{file}.db"));
    if !Path::new(&new).exists() && Path::new(&old).exists() {
        return old;
    }
    new
}

/// turns hh:mm into minutes after midnight.
fn parse_time(text: &str) -> Option<i64> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute) = (hour.parse::<i64>().ok()?, minute.parse::<i64>().ok()?);
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some(hour * 60 + minute)
}

impl Config {
    /// loads the settings, explaining the first thing that is wrong.
    pub fn load() -> Result<Config, String> {
        let demo = match or("DEMO", "off").to_lowercase().as_str() {
            "on" => true,
            "off" => false,
            _ => return Err("DEMO must be on or off".into()),
        };
        let environment = or("PLAID_ENV", "production");
        if !["production", "sandbox"].contains(&environment.as_str()) {
            return Err("PLAID_ENV must be production or sandbox".into());
        }
        let mut plaid_url = format!("https://{environment}.plaid.com");
        if let Ok(url) = need("PLAID_TEST_URL") {
            // only for tests against a fake plaid. secrets must never go anywhere else
            if !url.starts_with("http://127.0.0.1:") {
                return Err("PLAID_TEST_URL may only point at 127.0.0.1".into());
            }
            plaid_url = url;
        }
        let address = match need("PUBLIC_URL") {
            Err(_) if demo => "http://localhost:3000".into(),
            other => other?,
        };
        let (public_url, public_host) = parse_address(&address, demo)
            .ok_or("PUBLIC_URL must look like https://name.tailnet.ts.net")?;
        // the demo never knows a real login, so nothing learned there works anywhere else
        let logins = if demo {
            "demo".into()
        } else {
            need("ALLOWED_LOGINS")?
        };
        let logins: Vec<String> = logins
            .split(',')
            .map(|login| login.trim().to_lowercase())
            .filter(|login| !login.is_empty())
            .collect();
        if logins.is_empty() {
            return Err("ALLOWED_LOGINS has no logins in it".into());
        }
        let ai = match need("OLLAMA_URL") {
            Ok(url) => Some(Ollama::new(&url, &or("OLLAMA_MODEL", MODEL))?),
            Err(_) => None,
        };
        // the app used to be called stash, and settings from then still work
        let key = need("SPROUT_KEY").or_else(|e| need("STASH_KEY").map_err(|_| e))?;
        let key = parse_key(&key).ok_or("SPROUT_KEY must be 64 hex characters")?;
        let plaid = |name: &str| if demo { Ok(String::new()) } else { need(name) };
        // separate files, so made-up or sandbox data can't mix with real accounts
        let file = if demo { "demo" } else { &environment };
        Ok(Config {
            demo,
            ai,
            token_key: derive(&key, "tokens")?,
            database_key: derive(&key, "database")?,
            port: or("PORT", "8080")
                .parse()
                .map_err(|_| "PORT must be a number")?,
            database: database_path(&or("DATA_DIR", "/data"), file),
            sync_minute: parse_time(&or("SYNC_TIME", "02:00")).ok_or("SYNC_TIME must be hh:mm")?,
            plaid_client: plaid("PLAID_CLIENT_ID")?,
            plaid_secret: plaid("PLAID_SECRET")?,
            plaid_url,
            public_url,
            public_host,
            logins,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_address, parse_time};

    #[test]
    fn plain_http_is_for_the_demo_only() {
        let host = |url, demo| parse_address(url, demo).map(|(_, host)| host);
        assert_eq!(
            host("https://A.ts.net/", false).as_deref(),
            Some("a.ts.net")
        );
        assert_eq!(
            host("http://localhost:3000", true).as_deref(),
            Some("localhost:3000")
        );
        assert_eq!(host("http://localhost:3000", false), None);
        for url in [
            "http://a.ts.net",
            "http://localhost.evil.com",
            "http://localhost:",
            "https://a/b",
            "https://a; script-src *",
            "https://",
            "",
        ] {
            assert_eq!(host(url, true), None, "should refuse {url:?}");
        }
    }

    #[test]
    fn reads_clock_times() {
        assert_eq!(parse_time("02:00"), Some(120));
        assert_eq!(parse_time("23:59"), Some(1439));
        for text in ["24:00", "2", "02:60", "-1:00", ""] {
            assert_eq!(parse_time(text), None, "should reject {text:?}");
        }
    }
}
