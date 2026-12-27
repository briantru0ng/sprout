//! plaid's api, read-only and limited to transactions.

use crate::config::Config;
use crate::json::{Json, obj};
use crate::curl::{Post, post};
use std::time::Duration;
use std::thread;

/// plaid's own ceiling per page
const PAGE_SIZE: i64 = 500;
/// two years, the most plaid offers
const HISTORY_DAYS: i64 = 730;
const ATTEMPTS: u32 = 3;

/// whose plaid account a call goes through.
pub struct Access<'a> {
    pub config: &'a Config,
    pub client: String,
    pub secret: String,
}

/// a failed call. `code` is plaid's error code, or `NETWORK` if it never answered.
#[derive(Clone, Debug)]
pub struct PlaidError {
    pub code: String,
    pub message: String,
}

impl PlaidError {
    /// true when only the person can fix it, by signing in to the bank again.
    pub fn needs_login(&self) -> bool {
        const CODES: &[&str] = &[
            "ITEM_LOGIN_REQUIRED",
            "ACCESS_NOT_GRANTED",
            "NO_ACCOUNTS",
            "USER_PERMISSION_REVOKED",
            "INSUFFICIENT_CREDENTIALS",
        ];
        CODES.contains(&self.code.as_str())
    }

    /// true when trying again later may work.
    pub fn is_temporary(&self) -> bool {
        [
            "NETWORK",
            "INTERNAL_SERVER_ERROR",
            "RATE_LIMIT_EXCEEDED",
            "PLANNED_MAINTENANCE",
        ]
        .contains(&self.code.as_str())
            || self.code.starts_with("INSTITUTION_")
    }
}

/// one update's worth of changes, already gathered from every page.
#[derive(Default)]
pub struct Changes {
    /// added and modified transactions, oldest change first
    pub upserts: Vec<Json>,
    pub removed: Vec<String>,
    pub cursor: String,
    /// true once plaid has the full history from the bank
    pub complete: bool,
}

/// calls an endpoint, retrying when plaid or the network hiccups.
fn call(access: &Access, path: &str, mut body: Vec<(String, Json)>) -> Result<Json, PlaidError> {
    let config = access.config;
    // every call comes through here, so the demo can't reach plaid whatever else goes wrong
    if config.demo {
        return Err(PlaidError {
            code: "DEMO".into(),
            message: "demo mode doesn't use plaid".into(),
        });
    }
    body.push(("client_id".into(), access.client.as_str().into()));
    body.push(("secret".into(), access.secret.as_str().into()));
    let (url, body) = (
        format!("{}{path}", config.plaid_url),
        Json::Obj(body).to_string(),
    );
    let mut attempt = 0;
    loop {
        attempt += 1;
        let (status, text) = post(&Post {
            url: &url,
            header: "Plaid-Version: 2020-09-14",
            body: &body,
            seconds: 60,
            direct: false,
        });
        let answer = Json::parse(&text).unwrap_or(Json::Null);
        if status == 200 && answer != Json::Null {
            return Ok(answer);
        }
        let error = PlaidError {
            code: answer
                .get("error_code")
                .str()
                .unwrap_or("NETWORK")
                .to_string(),
            message: answer
                .get("error_message")
                .str()
                .unwrap_or("no answer")
                .to_string(),
        };
        let retry = matches!(status, 0 | 429 | 500..=599);
        if !retry || attempt == ATTEMPTS {
            return Err(error);
        }
        thread::sleep(Duration::from_secs(2 * u64::from(attempt)));
    }
}

/// turns fixed pairs into the growable body `call` needs.
fn body<const N: usize>(pairs: [(&str, Json); N]) -> Vec<(String, Json)> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// the redirect address that must be allowed in plaid's dashboard.
pub fn redirect_uri(config: &Config) -> String {
    format!("{}/connect", config.public_url)
}

/// plaid's id for healthequity. it offers no transactions there, only who you are, account numbers
/// and balances
pub const HEALTH_EQUITY: &str = "ins_133453";

/// starts a bank sign-in. with a token, repairs that connection instead of making one.
/// `is_balance` is for healthequity, which has only a balance to give.
pub fn link_token(
    access: &Access,
    existing: Option<&str>,
    is_balance: bool,
) -> Result<String, PlaidError> {
    let mut request = body([
        ("client_name", "Sprout".into()),
        ("language", "en".into()),
        ("country_codes", vec!["US".into()].into()),
        ("user", obj([("client_user_id", "owner".into())])),
        ("redirect_uri", redirect_uri(access.config).into()),
    ]);
    match existing {
        Some(token) => request.push(("access_token".into(), token.into())),
        // plaid won't start with a balance alone. of what else healthequity has, identity can't be
        // used to move money. we never ask for the identity itself
        None if is_balance => {
            request.push(("products".into(), vec!["identity".into()].into()));
        }
        None => {
            // transactions only: no account numbers, no identity, nothing that moves money
            request.push(("products".into(), vec!["transactions".into()].into()));
            let history = obj([("days_requested", HISTORY_DAYS.into())]);
            request.push(("transactions".into(), history));
        }
    }
    let answer = call(access, "/link/token/create", request)?;
    Ok(answer
        .get("link_token")
        .str()
        .unwrap_or_default()
        .to_string())
}

/// swaps the one-time token from the sign-in for (item id, access token).
pub fn exchange(access: &Access, public_token: &str) -> Result<(String, String), PlaidError> {
    let request = body([("public_token", public_token.into())]);
    let answer = call(access, "/item/public_token/exchange", request)?;
    match (
        answer.get("item_id").str(),
        answer.get("access_token").str(),
    ) {
        (Some(item), Some(token)) => Ok((item.to_string(), token.to_string())),
        _ => Err(PlaidError {
            code: "BAD_ANSWER".into(),
            message: "no token came back".into(),
        }),
    }
}

/// every account on a connection with its latest balance.
pub fn accounts(access: &Access, token: &str) -> Result<Vec<Json>, PlaidError> {
    let answer = call(
        access,
        "/accounts/get",
        body([("access_token", token.into())]),
    )?;
    Ok(answer.get("accounts").items().to_vec())
}

/// the same, asked of the bank right now. without transactions plaid never updates its own copy.
pub fn live_accounts(access: &Access, token: &str) -> Result<Vec<Json>, PlaidError> {
    let answer = call(
        access,
        "/accounts/balance/get",
        body([("access_token", token.into())]),
    )?;
    Ok(answer.get("accounts").items().to_vec())
}

/// ends a connection at plaid's side.
pub fn remove(access: &Access, token: &str) -> Result<(), PlaidError> {
    call(
        access,
        "/item/remove",
        body([("access_token", token.into())]),
    )
    .map(|_| ())
}

/// gathers everything that changed since the cursor.
pub fn changes(access: &Access, token: &str, start: &str) -> Result<Changes, PlaidError> {
    let mut restarts = 0;
    loop {
        match all_pages(access, token, start) {
            // the data shifted while paging, and plaid says to begin again from the start
            Err(e) if e.code == "TRANSACTIONS_SYNC_MUTATION_DURING_PAGINATION" && restarts < 3 => {
                restarts += 1;
            }
            result => return result,
        }
    }
}

/// walks the pages of one update.
fn all_pages(access: &Access, token: &str, start: &str) -> Result<Changes, PlaidError> {
    let mut changes = Changes {
        cursor: start.to_string(),
        ..Changes::default()
    };
    loop {
        let mut request = body([("access_token", token.into()), ("count", PAGE_SIZE.into())]);
        if !changes.cursor.is_empty() {
            request.push(("cursor".into(), changes.cursor.as_str().into()));
        }
        let page = call(access, "/transactions/sync", request)?;
        changes.upserts.extend_from_slice(page.get("added").items());
        changes
            .upserts
            .extend_from_slice(page.get("modified").items());
        let gone = page.get("removed").items().iter();
        changes
            .removed
            .extend(gone.filter_map(|t| t.get("transaction_id").str().map(Into::into)));
        let status = page.get("transactions_update_status").str();
        changes.complete = status == Some("HISTORICAL_UPDATE_COMPLETE");
        // an empty cursor means the bank's data isn't ready yet
        changes.cursor = page
            .get("next_cursor")
            .str()
            .unwrap_or_default()
            .to_string();
        if !page.get("has_more").is_true() || changes.cursor.is_empty() {
            return Ok(changes);
        }
    }
}
