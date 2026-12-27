//! who may ask, and what each address does.

use crate::session::{
    self, Attempt, DEMO_CODE, Setup, has_demo_code, is_enrolled, is_signed_in, sign_in, sign_out,
};
use crate::plaid::{Access, HEALTH_EQUITY, PlaidError, exchange, link_token, redirect_uri, remove};
use crate::categories::{is_income, is_income_sql, is_move};
use crate::store::{match_transfers, meta, set_meta, set_subtype};
use crate::loans::{self, Loan, MAX_LOANS};
use crate::held::{self, Held, MAX_HELD, MAX_MONTHLY, Monthly, Size};
use crate::own::{COLORS, MAX_HEADS, MAX_OWN, Names, is_choice};
use crate::goals::{self, Goal, MAX_GOALS, Part};
use crate::forecast::{self, Change, Event, MAX_EVENTS, MAX_PLANS, MAX_YEARS, Plan};
use crate::date::{Day, local_now, parse, to_ymd, unix_now};
use crate::http::{Request, Response};
use crate::crypto::{from_hex, open, seal, to_hex};
use crate::json::{Json, obj};
use crate::config::Config;
use crate::ollama::{MODEL, Ollama};
use crate::ai::understand;
use crate::trends::trends;
use crate::worth::worth;
use crate::plan;
use crate::own;
use crate::ai;
use crate::sync::{App, Spaces};
use std::collections::HashSet;
use std::sync::Arc;
use crate::report;
use std::thread;

/// plaid's sign-in tokens for a repair last this long, new ones last longer
const LINK_LIFETIME: i64 = 30 * 60;

/// plenty for a sentence, and too little to stuff the model with
const MAX_QUESTION: usize = 300;

/// the most transactions filed in one go, so one request can't hold the database for long
const MAX_FILED: usize = 200;

/// a million dollars a month, in cents. anything above is a typo
const MAX_LIMIT: i64 = 100_000_000;

/// a hundred million dollars, in cents
const MAX_TARGET: i64 = 10_000_000_000;

/// ten million dollars, in cents. small enough that decades of interest still fit in a number
const MAX_OWED: i64 = 1_000_000_000;

/// 100% a year, in thousandths of a percent
const MAX_RATE: i64 = 100_000;

/// payments older than this aren't in the bank's history, so an older balance would be too high
const MAX_LOAN_DAYS: i64 = 730;

/// ten years back is plenty for an old balance, and stops a mistyped year
const MAX_HELD_DAYS: i64 = 3650;

/// a goal's, loan's or category's name has to fit on a phone
const MAX_NAME: usize = 40;

/// the name of a drawing, or an emoji, which can take several characters
const MAX_ICON: usize = 20;

/// only /connect may load plaid's sign-in. that page shares our address, so its scripts are
/// held to the linking requests by the path at the end of LINKING, and `isolated` keeps
/// them from reading any other page. plaid documents these sources, inline ones included.
const CONNECT: &str = "default-src 'none'; script-src 'self' 'unsafe-inline' https://cdn.plaid.com; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: https://cdn.plaid.com; \
    frame-src https://cdn.plaid.com; base-uri 'none'; form-action 'none'; \
    frame-ancestors 'none'; connect-src https://production.plaid.com https://sandbox.plaid.com \
    https://cdn.plaid.com";
const LINKING: &str = "/api/link/";

/// a refused or failed request: the status and what to tell the person.
struct Refusal(u16, String);

impl From<String> for Refusal {
    fn from(message: String) -> Refusal {
        eprintln!("❌ ERROR: {message}");
        Refusal(
            500,
            "Something went wrong. The server log has the details.".into(),
        )
    }
}

impl From<PlaidError> for Refusal {
    fn from(error: PlaidError) -> Refusal {
        eprintln!("❌ ERROR: plaid: {} {}", error.code, error.message);
        Refusal(
            502,
            format!("Plaid said no: {} ({})", error.message, error.code),
        )
    }
}

type Answer = Result<Json, Refusal>;

/// shorthand for a refusal.
fn refuse<T>(status: u16, message: &str) -> Result<T, Refusal> {
    Err(Refusal(status, message.to_string()))
}

/// checks that a request comes from an allowed person using our own page. says whose
/// device it is, and gives that person's space. which account is used is up to the sign-in.
fn check<'a>(
    spaces: &'a Spaces,
    request: &Request,
) -> Result<(String, &'a Arc<App>), &'static str> {
    let config = &spaces.main.config;
    // stops other sites from pointing their own domain at this server
    if request.header("host").map(str::to_lowercase).as_deref() != Some(&*config.public_host) {
        return Err("Open Sprout at its own address.");
    }
    // tailscale serve sets this header itself and removes any copy a visitor sends
    let login = if config.demo {
        // nothing real to protect, and it should open without tailscale
        Some("demo".to_string())
    } else {
        request
            .header("tailscale-user-login")
            .map(str::to_lowercase)
    };
    let found = login.and_then(|login| spaces.of(&login).map(|app| (login, app)));
    let Some((login, app)) = found else {
        return Err("This Tailscale login isn't allowed to use Sprout.");
    };
    if request.method == "POST" {
        // browsers always send origin on a post, so another site can't press our buttons
        let ours = request.header("origin").map(str::to_lowercase);
        let json = request
            .header("content-type")
            .is_some_and(|t| t.starts_with("application/json"));
        if ours.as_deref() != Some(&*config.public_url) || !json {
            return Err("This request didn't come from Sprout's own page.");
        }
    }
    Ok((login, app))
}

/// the session cookie's name. the prefix makes browsers insist on https and on this exact
/// host. the demo on plain http can't have that.
fn cookie_name(config: &Config) -> &'static str {
    if config.public_url.starts_with("https:") {
        "__Host-sprout"
    } else {
        "sprout-demo"
    }
}

/// sets the session cookie, or clears it when there is no token. pages on other sites can't
/// make the browser send it, and scripts can't read it.
fn set_cookie(config: &Config, response: &mut Response, token: &str) {
    let name = cookie_name(config);
    let secure = if name.starts_with("__") {
        "; Secure"
    } else {
        ""
    };
    let age = if token.is_empty() { "; Max-Age=0" } else { "" };
    let cookie = format!("{name}={token}; Path=/; HttpOnly; SameSite=Strict{secure}{age}");
    response.headers.push(("Set-Cookie", cookie));
}

/// what the cookie holds: the account, to know which database has the session, and the token.
/// changing the account gains nothing, because the token must be that account's.
fn ticket(login: &str, token: &str) -> String {
    format!("{}.{token}", to_hex(login.as_bytes()))
}

/// a signed-in account and its space, the only one the rest of the request can reach.
struct Account<'a> {
    login: String,
    app: &'a Arc<App>,
    token: &'a str,
}

/// the account this browser is signed in to, if any.
fn signed_in<'a>(
    spaces: &'a Spaces,
    device: &str,
    request: &'a Request,
) -> Result<Option<Account<'a>>, String> {
    let cookie = request.cookie(cookie_name(&spaces.main.config));
    let Some((login, token)) = cookie.and_then(|cookie| cookie.split_once('.')) else {
        return Ok(None);
    };
    let Some(login) = from_hex(login).and_then(|bytes| String::from_utf8(bytes).ok()) else {
        return Ok(None);
    };
    let Some(app) = spaces.of(&login) else {
        return Ok(None);
    };
    let is_live = is_signed_in(&app.db(), &login, device, token, unix_now())?;
    Ok(is_live.then_some(Account { login, app, token }))
}

/// answers every request.
pub fn handle(spaces: &Spaces, request: &Request) -> Response {
    let config = &spaces.main.config;
    let mut response = route(spaces, request);
    // the demo never loads plaid's script, not even here
    if request.path == "/connect" && !config.demo {
        let policy = format!("{CONNECT} {}{LINKING}", config.public_url);
        response.headers.push(("Content-Security-Policy", policy));
    } else {
        response = response.isolated();
    }
    response.headers.extend([
        ("Cross-Origin-Resource-Policy", "same-origin".to_string()),
        (
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=()".to_string(),
        ),
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Referrer-Policy", "same-origin".to_string()),
        ("Cache-Control", "no-store".to_string()),
    ]);
    response
}

/// adds the demo's banner to a page.
fn page(config: &Config, html: &str) -> Response {
    let banner = if config.demo {
        r#"<p class="banner">Demo: made-up data</p>"#
    } else {
        ""
    };
    let html = html.replace("<!-- banner -->", banner);
    Response::new(200, "text/html; charset=utf-8", html)
}

/// picks the page or data for an address.
fn route(spaces: &Spaces, request: &Request) -> Response {
    let (method, path) = (request.method.as_str(), request.path.as_str());
    // docker's health check comes from inside the container, without a login
    if (method, path) == ("GET", "/healthz") {
        let answers = |app: &Arc<App>| app.db().rows("SELECT 1", &[]).is_ok();
        return match spaces.all().all(answers) {
            true => Response::new(200, "text/plain", "ok"),
            false => Response::new(500, "text/plain", "database is not answering"),
        };
    }
    let (device, app) = match check(spaces, request) {
        Ok(found) => found,
        Err(reason) => return Response::new(403, "text/plain; charset=utf-8", reason),
    };
    const SCRIPT: &str = "text/javascript; charset=utf-8";
    // the pages themselves hold no data, so they load without a session
    match (method, path) {
        ("GET", "/") => page(&app.config, include_str!("../web/index.html")),
        ("GET", "/connect") => page(&app.config, include_str!("../web/connect.html")),
        ("GET", "/app.js") => Response::new(200, SCRIPT, include_str!("../web/app.js")),
        ("GET", "/icons.js") => Response::new(200, SCRIPT, include_str!("../web/icons.js")),
        ("GET", "/dom.js") => Response::new(200, SCRIPT, include_str!("../web/dom.js")),
        ("GET", "/layout.js") => Response::new(200, SCRIPT, include_str!("../web/layout.js")),
        ("GET", "/theme.js") => Response::new(200, SCRIPT, include_str!("../web/theme.js")),
        ("GET", "/connect.js") => Response::new(200, SCRIPT, include_str!("../web/connect.js")),
        ("GET", "/style.css") => Response::new(
            200,
            "text/css; charset=utf-8",
            include_str!("../web/style.css"),
        ),
        ("GET", "/icon.svg") => {
            Response::new(200, "image/svg+xml", include_str!("../web/icon.svg"))
        }
        ("POST", "/api/signin") => {
            enter(spaces, &device, request).unwrap_or_else(|e| to_response(Err(e)))
        }
        ("POST", "/api/setup/start" | "/api/setup/finish") => {
            set_up(spaces, &device, request).unwrap_or_else(|e| to_response(Err(e)))
        }
        _ => match signed_in(spaces, &device, request) {
            Ok(Some(account)) => private(&account, request),
            Ok(None) => locked(app, &device),
            Err(error) => Err(error.into()),
        }
        .unwrap_or_else(|e| to_response(Err(e))),
    }
}

/// signs in with an email and a code, from any device that may use the app.
fn enter(spaces: &Spaces, device: &str, request: &Request) -> Result<Response, Refusal> {
    let body = Json::parse(&request.body).unwrap_or(Json::Null);
    let code = body.get("code").str().unwrap_or_default();
    let typed = body.get("email").str().unwrap_or_default().trim();
    let login = match typed {
        // the page fills in the device's own, so an empty box means that too
        "" => device.to_string(),
        typed => typed.to_lowercase(),
    };
    let login = login.as_str();
    let Some(app) = spaces.of(login) else {
        eprintln!("⚠️ WARNING: {device} tried an email that has no account");
        return refuse(400, NO_MATCH);
    };
    let attempt = sign_in(&app.db(), &app.config, login, device, code, unix_now())?;
    match attempt {
        // only the person's own device is told that nothing is set up yet
        Attempt::NotSetUp if login != device => refuse(400, NO_MATCH),
        Attempt::Welcome(token) => {
            let mut response = to_response(Ok(obj([("ok", true.into())])));
            set_cookie(&app.config, &mut response, &ticket(login, &token));
            if login == device {
                println!("🔑 SIGN IN: {login}");
            } else {
                println!("🔑 SIGN IN: {login}, on a device of {device}");
            }
            Ok(response)
        }
        problem => refuse_attempt(login, &problem),
    }
}

/// the same words for a wrong code and an unknown email, so neither gives the other away
const NO_MATCH: &str =
    "That didn't work. Check the email, or wait for the next code and try again.";

/// explains why a code didn't get anyone in.
fn refuse_attempt<T>(login: &str, problem: &Attempt) -> Result<T, Refusal> {
    match problem {
        Attempt::Wrong => {
            eprintln!("⚠️ WARNING: wrong code for {login}");
            refuse(400, NO_MATCH)
        }
        Attempt::Locked(seconds) => {
            eprintln!("⚠️ WARNING: sign-in for {login} is locked for {seconds} more seconds");
            let minutes = (seconds + 59) / 60;
            refuse(
                429,
                &format!(
                    "Too many wrong codes. Try again in {minutes} minute{}, or run sprout unlock on the server.",
                    if minutes == 1 { "" } else { "s" }
                ),
            )
        }
        Attempt::NotSetUp | Attempt::Welcome(_) => {
            refuse(409, "No authenticator is set up for this login yet.")
        }
    }
}

/// lets a person with a separate space set up their own authenticator. the main space already
/// holds data, so there it takes the server's terminal. the first one takes the person's own
/// device, or anyone in the family could claim the space.
fn set_up(spaces: &Spaces, device: &str, request: &Request) -> Result<Response, Refusal> {
    const ASK: &str = "An authenticator is already set up. Sign in with it, or ask whoever runs the server for a new one.";
    let account = signed_in(spaces, device, request)?;
    let known = account.is_some();
    let login = account.map_or_else(|| device.to_string(), |account| account.login);
    let login = login.as_str();
    let Some(app) = spaces.of(login) else {
        return refuse(403, ASK);
    };
    if app.owner.is_none() {
        return refuse(403, "Set up this login on the server, with sprout enroll.");
    }
    let body = Json::parse(&request.body).unwrap_or(Json::Null);
    let code = body.get("code").str().unwrap_or_default();
    let now = unix_now();
    let db = app.db();
    if request.path == "/api/setup/start" {
        return match session::start_setup(&db, &app.config, login, known, code, now)? {
            Setup::Done(setup) => Ok(to_response(Ok(setup))),
            Setup::Refused(problem) => refuse_attempt(login, &problem),
            Setup::NotAllowed | Setup::Expired => refuse(403, ASK),
        };
    }
    match session::finish_setup(&db, &app.config, login, device, known, code, now)? {
        Setup::Done(token) => {
            println!("🔑 SETUP: {login} set up an authenticator");
            let mut response = to_response(Ok(obj([("ok", true.into())])));
            set_cookie(&app.config, &mut response, &ticket(login, &token));
            Ok(response)
        }
        Setup::Refused(problem) => refuse_attempt(login, &problem),
        Setup::NotAllowed => refuse(403, ASK),
        Setup::Expired => refuse(
            410,
            "That took too long or had too many tries. Start again.",
        ),
    }
}

/// what someone without a session gets: whose device this is, and whether they can set it up.
fn locked(app: &App, device: &str) -> Result<Response, Refusal> {
    let db = app.db();
    let mut answer = vec![
        ("error".to_string(), "Sign in to continue.".into()),
        ("login".to_string(), device.into()),
        ("enrolled".to_string(), is_enrolled(&db, device)?.into()),
    ];
    if app.owner.is_some() && session::is_unclaimed(&db, device)? {
        answer.push(("setup".to_string(), true.into()));
    }
    if has_demo_code(&db, &app.config)? {
        answer.push(("code".to_string(), DEMO_CODE.into()));
    }
    let body = Json::Obj(answer).to_string();
    Ok(Response::new(401, "application/json", body))
}

/// everything that needs a session. any address added below is covered.
fn private(account: &Account, request: &Request) -> Result<Response, Refusal> {
    let Account { login, app, token } = account;
    Ok(match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/api/signout") => {
            sign_out(&app.db(), token)?;
            let mut response = to_response(Ok(obj([("ok", true.into())])));
            set_cookie(&app.config, &mut response, "");
            response
        }
        ("GET", "/api/export.csv") => match export(app) {
            Ok(text) => {
                let mut file = Response::new(200, "text/csv; charset=utf-8", text);
                let name = "attachment; filename=\"sprout.csv\"".to_string();
                file.headers.push(("Content-Disposition", name));
                file
            }
            Err(error) => to_response(Err(error.into())),
        },
        ("GET", "/api/me") => to_response(Ok(obj([("login", login.as_str().into())]))),
        ("GET", _) => to_response(read(app, request)),
        ("POST", _) => to_response(write(app, request)),
        _ => Response::new(405, "text/plain", "not supported"),
    })
}

/// builds the csv. one at a time across all spaces, because a long history takes most of the
/// memory there is.
fn export(app: &App) -> Result<String, String> {
    let _turn = app.export_turn();
    report::csv(&app.db())
}

/// wraps an answer as a json response.
fn to_response(answer: Answer) -> Response {
    let (status, body) = match answer {
        Ok(body) => (200, body),
        Err(Refusal(status, message)) => (status, obj([("error", message.into())])),
    };
    Response::new(status, "application/json", body.to_string())
}

/// addresses that only read.
fn read(app: &App, request: &Request) -> Answer {
    let today = local_now().0;
    match request.path.as_str() {
        "/api/home" => Ok(report::home(&app.db(), request, today)?),
        "/api/activity" => Ok(report::activity(&app.db(), request, today)?),
        "/api/plan" => Ok(plan::plan(&app.db(), today)?),
        "/api/trends" => Ok(trends(&app.db(), today)?),
        "/api/worth" => Ok(worth(&app.db(), request, today)?),
        "/api/accounts" => accounts(app, today),
        "/api/ai" => Ok(ai_status(app)),
        "/api/categories" => Ok(report::categories(&app.db())?),
        "/api/goals" => Ok(goals::goals(&app.db(), today)?),
        "/api/forecast" => Ok(forecast::forecast(&app.db(), today)?),
        "/api/loans" => Ok(loans::loans(&app.db(), today)?),
        "/api/loan/payees" => Ok(loans::payees(&app.db(), today)?),
        "/api/link/pending" => pending_link(app),
        _ => refuse(404, "There's nothing at this address."),
    }
}

/// addresses that change something.
fn write(app: &Arc<App>, request: &Request) -> Answer {
    let Ok(body) = Json::parse(&request.body) else {
        return refuse(400, "The request wasn't valid.");
    };
    match request.path.as_str() {
        "/api/sync" => sync_now(app),
        "/api/category" => set_category(app, &body),
        "/api/category/save" => save_category(app, &body),
        "/api/category/remove" => remove_category(app, &body),
        "/api/group/save" => save_head(app, &body),
        "/api/group/remove" => remove_head(app, &body),
        "/api/look" => set_look(app, &body),
        "/api/goal" => save_goal(app, &body),
        "/api/goal/remove" => remove_goal(app, &body),
        "/api/forecast" => save_plan(app, &body),
        "/api/forecast/remove" => remove_plan(app, &body),
        "/api/forecast/accounts" => skip_accounts(app, &body),
        "/api/loan" => save_loan(app, &body),
        "/api/loan/remove" => remove_loan(app, &body),
        "/api/limit" => set_limit(app, &body),
        "/api/account" => save_held(app, &body),
        "/api/account/remove" => remove_held(app, &body),
        "/api/account/type" => set_type(app, &body),
        "/api/transfer" => decide_transfer(app, &body),
        "/api/guesses" => accept_guesses(app, &body),
        "/api/ask" => ask(app, &body),
        "/api/ai" => set_ai(app, &body),
        "/api/plaid" => save_keys(app, &body),
        "/api/link/token" => start_link(app, &body),
        "/api/link/finish" => finish_link(app, &body),
        "/api/disconnect" => disconnect(app, &body),
        _ => refuse(404, "There's nothing at this address."),
    }
}

/// the accounts, and whether this space can connect more.
fn accounts(app: &App, today: Day) -> Answer {
    let keys = obj([
        // only ever whether they're there. the keys themselves never leave the server
        ("ready", app.access()?.is_some().into()),
        ("own", app.owner.is_some().into()),
        ("env", app.config.plaid_env.as_str().into()),
        ("redirect", redirect_uri(&app.config).into()),
    ]);
    let mut answer = report::accounts(&app.db(), today)?;
    if let Json::Obj(parts) = &mut answer {
        parts.push(("plaid".to_string(), keys));
    }
    Ok(answer)
}

/// saves the plaid account of a separate space, once plaid accepts it. this must stay outside
/// /api/link/, which is what plaid's own script on /connect can reach.
fn save_keys(app: &App, body: &Json) -> Answer {
    if app.owner.is_none() {
        return refuse(403, "The main space uses the Plaid keys in .env.");
    }
    let (client, secret) = (field(body, "client")?.trim(), field(body, "secret")?.trim());
    let is_key = |text: &str| {
        (1..=100).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
    };
    if !is_key(client) || !is_key(secret) {
        return refuse(
            400,
            "Plaid keys are only letters and numbers. Copy them again.",
        );
    }
    let sql = "SELECT 1 FROM items WHERE status NOT IN ('disconnected', 'manual') LIMIT 1";
    let has_banks = !app.db().rows(sql, &[])?.is_empty();
    // a connection belongs to the plaid account that made it
    if has_banks && app.access()?.is_some_and(|old| old.client != client) {
        return refuse(
            409,
            "Your banks are connected through another Plaid account. Disconnect them before changing the client ID.",
        );
    }
    let access = Access {
        config: &app.config,
        client: client.to_string(),
        secret: secret.to_string(),
    };
    // asking for a sign-in shows both a wrong key and an address that isn't allowed yet
    link_token(&access, None, false)?;
    app.save_access(&access)?;
    // a sign-in begun with the old keys can't be finished with these
    app.db().run("DELETE FROM meta WHERE key = 'link'", &[])?;
    Ok(obj([("ok", true.into())]))
}

/// the plaid account to use, or what to do when there's none yet.
fn need_access(app: &App) -> Result<Access<'_>, Refusal> {
    match app.access()? {
        Some(access) => Ok(access),
        None => refuse(409, "Add your Plaid keys on the Accounts page first."),
    }
}

/// a required text field.
fn field<'a>(body: &'a Json, name: &str) -> Result<&'a str, Refusal> {
    match body.get(name).str() {
        Some(text) if !text.is_empty() => Ok(text),
        _ => refuse(400, "The request was missing something."),
    }
}

/// syncs every bank right away.
fn sync_now(app: &App) -> Answer {
    match app.sync(None)? {
        None => refuse(409, "A sync is already running. Try again in a minute."),
        Some(outcome) => Ok(obj([
            ("updated", (outcome.updated as i64).into()),
            ("failed", (outcome.failed as i64).into()),
        ])),
    }
}

/// files one or more transactions, and optionally everything from the same merchants. all of them
/// or none, so a failure can't leave half a selection filed. `left` is how many from the same
/// merchants keep an older choice of their own, and `all` changes those too.
fn set_category(app: &App, body: &Json) -> Answer {
    let category = field(body, "category")?;
    let ids: Vec<&str> = body
        .get("ids")
        .items()
        .iter()
        .filter_map(Json::str)
        .collect();
    if ids.is_empty() || ids.len() != body.get("ids").items().len() {
        return refuse(400, "The request was missing something.");
    }
    if ids.len() > MAX_FILED {
        return refuse(400, "That's too many at once. Pick 200 or fewer.");
    }
    let db = app.db();
    if !is_choice(&Names::load(&db)?, category) {
        return refuse(400, "That category doesn't exist.");
    }
    let mut merchants = Vec::new();
    for id in &ids {
        let sql = "SELECT merchant_key, amount FROM transactions WHERE id = ?";
        let rows = db.rows(sql, &[(*id).into()])?;
        let Some(row) = rows.first() else {
            return refuse(404, "That transaction is gone. Reload the page.");
        };
        merchants.push((row.text(0), row.int(1)));
    }
    let (always, all) = (body.get("always").is_true(), body.get("all").is_true());
    let left = db.atomic(|| {
        for (id, (merchant, amount)) in ids.iter().zip(&merchants) {
            if always {
                let sql = "INSERT INTO rules VALUES (?, ?)
                    ON CONFLICT(merchant_key) DO UPDATE SET category = excluded.category";
                db.run(sql, &[merchant.as_str().into(), category.into()])?;
            }
            // a rule covers this one too, so later changes to the rule reach it
            // except money out filed as income, which a rule never does by itself
            let is_covered = always && !(is_income(category) && *amount > 0);
            let own = (!is_covered).then_some(category);
            let sql = "UPDATE transactions SET user_category = ? WHERE id = ?";
            db.run(sql, &[own.into(), (*id).into()])?;
            if !is_move(category) {
                // calling it spending means it was not a transfer after all
                let sql =
                    "UPDATE transfers SET status = 'filed' WHERE status <> 'rejected' AND (out_id = ?1 OR in_id = ?1)";
                db.run(sql, &[(*id).into()])?;
            }
        }
        let mut left = 0;
        let mut seen = HashSet::new();
        for (merchant, _) in &merchants {
            if !always || !seen.insert(merchant) {
                continue;
            }
            // the same ones an income rule skips are left out here
            let older = format!(
                "merchant_key = ?1 AND user_category <> ?2 AND NOT ({} AND amount > 0)",
                is_income_sql("?2")
            );
            let values = [merchant.as_str().into(), category.into()];
            if all {
                let sql = format!("UPDATE transactions SET user_category = NULL WHERE {older}");
                db.run(&sql, &values)?;
            } else {
                let sql = format!("SELECT COUNT(*) FROM transactions WHERE {older}");
                left += db.rows(&sql, &values)?.first().map_or(0, |row| row.int(0));
            }
        }
        match_transfers(&db)?;
        Ok(left)
    })?;
    Ok(obj([("ok", true.into()), ("left", left.into())]))
}

/// a name someone typed, tidied up.
fn typed_name(body: &Json) -> Result<&str, Refusal> {
    let name = body.get("name").str().unwrap_or_default().trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.contains(char::is_control) {
        return refuse(400, "A name needs 1 to 40 characters.");
    }
    Ok(name)
}

/// adds a category, or renames one you added.
fn save_category(app: &App, body: &Json) -> Answer {
    let name = typed_name(body)?;
    let db = app.db();
    let names = Names::load(&db)?;
    if let Some(id) = body.get("id").int() {
        let Some(own) = names.all().iter().find(|own| own.id == id) else {
            return refuse(404, "That category is gone. Reload the page.");
        };
        if names.is_taken(&own.group, name, Some(id)) {
            return refuse(409, "That group already has a category with this name.");
        }
        own::rename(&db, id, name)?;
        return Ok(obj([("slug", own.slug.as_str().into())]));
    }
    let group = field(body, "group")?;
    if !names.is_group(group) {
        return refuse(400, "That group doesn't exist.");
    }
    if names.is_taken(group, name, None) {
        return refuse(409, "That group already has a category with this name.");
    }
    if names.all().len() >= MAX_OWN {
        return refuse(
            409,
            "You've added 50 categories, which is the most there can be. Remove one first.",
        );
    }
    Ok(obj([("slug", own::add(&db, group, name)?.into())]))
}

/// removes a category you added. its purchases go back to how they were sorted before.
fn remove_category(app: &App, body: &Json) -> Answer {
    let db = app.db();
    let names = Names::load(&db)?;
    let id = body.get("id").int();
    let Some(own) = names.all().iter().find(|own| Some(own.id) == id) else {
        return refuse(404, "That category is gone. Reload the page.");
    };
    own::remove(&db, own)?;
    Ok(obj([("ok", true.into())]))
}

/// adds a group of your own, or renames one. what it counts as is set once, because changing it
/// would move old purchases between spending and income.
fn save_head(app: &App, body: &Json) -> Answer {
    let name = typed_name(body)?;
    let db = app.db();
    let names = Names::load(&db)?;
    let id = body.get("id").int();
    if names.is_head_taken(name, id) {
        return refuse(409, "There's already a group with this name.");
    }
    if let Some(id) = id {
        let Some(head) = names.heads().iter().find(|head| head.id == id) else {
            return refuse(404, "That group is gone. Reload the page.");
        };
        own::rename_head(&db, id, name)?;
        return Ok(obj([("slug", head.slug.as_str().into())]));
    }
    if names.heads().len() >= MAX_HEADS {
        return refuse(
            409,
            "You've added 12 groups, which is the most there can be. Remove one first.",
        );
    }
    let slug = own::add_head(&db, name, body.get("is_income").is_true())?;
    Ok(obj([("slug", slug.into())]))
}

/// removes a group you added and the categories in it.
fn remove_head(app: &App, body: &Json) -> Answer {
    let db = app.db();
    let names = Names::load(&db)?;
    let id = body.get("id").int();
    let Some(head) = names.heads().iter().find(|head| Some(head.id) == id) else {
        return refuse(404, "That group is gone. Reload the page.");
    };
    own::remove_head(&db, &names, head)?;
    Ok(obj([("ok", true.into())]))
}

/// keeps the icon for a group or category, and the colour of a group you added. the built-in
/// colours stay, because they were checked next to each other.
fn set_look(app: &App, body: &Json) -> Answer {
    let slug = field(body, "slug")?;
    let db = app.db();
    let names = Names::load(&db)?;
    if !names.is_group(slug) && !names.is_known(slug) {
        return refuse(400, "That category doesn't exist.");
    }
    let icon = body.get("icon").str().map(str::trim);
    let icon = icon.filter(|icon| !icon.is_empty());
    if icon.is_some_and(|icon| icon.chars().count() > MAX_ICON || icon.contains(char::is_control)) {
        return refuse(
            400,
            "An icon can be one of the drawings, an emoji or two letters.",
        );
    }
    let color = body.get("color").str();
    let is_own = names.heads().iter().any(|head| head.slug == slug);
    if color.is_some_and(|color| !is_own || !COLORS.contains(&color)) {
        return refuse(400, "That color can't be used here.");
    }
    own::set_look(&db, slug, icon, color)?;
    Ok(obj([("ok", true.into())]))
}

/// adds a savings goal, or changes one.
fn save_goal(app: &App, body: &Json) -> Answer {
    let name = typed_name(body)?;
    let target = match body.get("target").int() {
        Some(cents) if (1..=MAX_TARGET).contains(&cents) => cents,
        _ => return refuse(400, "A goal must be between $0.01 and $100,000,000."),
    };
    let by = match body.get("by") {
        Json::Null => None,
        by => match by.str().and_then(parse) {
            Some(day) if day > local_now().0 => Some(day),
            _ => return refuse(400, "Pick a date that's still ahead, or leave it empty."),
        },
    };
    let id = body.get("id").int();
    let db = app.db();
    let (choices, parts) = (goals::choices(&db)?, goals::parts(&db)?);
    let mut wanted: Vec<Part> = Vec::new();
    for part in body.get("parts").items() {
        let account = part.get("account").str().unwrap_or_default();
        let Some(choice) = choices.iter().find(|choice| choice.id == account) else {
            return refuse(400, "One of those accounts can't count toward a goal.");
        };
        if wanted.iter().any(|seen| seen.account == account) {
            return refuse(400, "An account can be listed only once.");
        }
        let free = choice.balance - goals::set_aside(&parts, account, id);
        let amount = match part.get("amount") {
            Json::Null => {
                if goals::rest_of(&parts, account).is_some_and(|goal| Some(goal) != id) {
                    return refuse(
                        409,
                        "Another goal already has what's left in that account. Enter an amount.",
                    );
                }
                None
            }
            amount => match amount.int() {
                Some(cents) if cents >= 0 && cents <= free.max(0) => Some(cents),
                _ => return refuse(400, "That's more than the account has free."),
            },
        };
        wanted.push(Part {
            goal: id.unwrap_or_default(),
            account: account.to_string(),
            amount,
        });
    }
    if wanted.is_empty() {
        return refuse(400, "Pick at least one account.");
    }
    let count = db.rows("SELECT COUNT(*) FROM goals", &[])?;
    if id.is_none() && count.first().is_some_and(|row| row.int(0) >= MAX_GOALS) {
        return refuse(
            409,
            "You have 20 goals, which is the most there can be. Remove one first.",
        );
    }
    let goal = Goal {
        name,
        target,
        by,
        parts: &wanted,
    };
    if !goals::save(&db, id, &goal)? {
        return refuse(404, "That goal is gone. Reload the page.");
    }
    Ok(obj([("ok", true.into())]))
}

/// a number that has to be in a range.
fn within(body: &Json, name: &str, least: i64, most: i64, refusal: &str) -> Result<i64, Refusal> {
    match body.get(name).int() {
        Some(number) if (least..=most).contains(&number) => Ok(number),
        _ => refuse(400, refusal),
    }
}

/// the same, or nothing when it was left empty.
fn maybe_within(
    body: &Json,
    name: &str,
    least: i64,
    most: i64,
    refusal: &str,
) -> Result<Option<i64>, Refusal> {
    match body.get(name) {
        Json::Null => Ok(None),
        _ => within(body, name, least, most, refusal).map(Some),
    }
}

/// one event of a plan.
fn plan_event(body: &Json, this_year: i64) -> Result<Event, Refusal> {
    const AMOUNT: &str = "An amount must be between $0.01 and $100,000,000.";
    const YEAR: &str = "Pick a year within the next 80.";
    // an older one stays with its plan, though it no longer changes anything
    let oldest = this_year - MAX_YEARS;
    let start = within(body, "start", oldest, this_year + MAX_YEARS, YEAR)?;
    let until = || {
        let words = "The last year can't be before the first.";
        maybe_within(body, "until", start, this_year + MAX_YEARS, words)
    };
    let amount = || match within(body, "amount", -MAX_TARGET, MAX_TARGET, AMOUNT)? {
        0 => refuse(400, AMOUNT),
        cents => Ok(cents),
    };
    let change = match field(body, "kind")? {
        "work" => Change::Work {
            share: within(body, "share", 1, 100, "Enter 1 to 100% of your income.")?,
            until: until()?,
        },
        "yearly" => Change::Yearly {
            amount: amount()?,
            until: until()?,
        },
        "once" => Change::Once { amount: amount()? },
        "home" => {
            let price = within(body, "amount", 1, MAX_TARGET, AMOUNT)?;
            let words = "The down payment can't be more than the price.";
            Change::Home {
                price,
                down: within(body, "down", 0, price, words)?,
                rate: within(body, "rate", 0, 20_000, "A loan's rate must be 0 to 20%.")?,
                years: within(body, "years", 1, 40, "A loan can run 1 to 40 years.")?,
            }
        }
        _ => return refuse(400, "Pick what kind of event it is."),
    };
    Ok(Event {
        name: typed_name(body)?.to_string(),
        start,
        change,
    })
}

/// adds a forecast plan, or replaces one with all its events.
fn save_plan(app: &App, body: &Json) -> Answer {
    const GROWTH: &str = "Growth must be 0 to 15% a year.";
    const AMOUNT: &str = "An amount must be between $0 and $100,000,000.";
    let this_year = to_ymd(local_now().0).0;
    let mut events = Vec::new();
    for event in body.get("events").items() {
        events.push(plan_event(event, this_year)?);
    }
    if events.len() > MAX_EVENTS {
        return refuse(400, "A plan can have up to 20 events.");
    }
    let plan = Plan {
        id: body.get("id").int(),
        name: typed_name(body)?.to_string(),
        growth: within(body, "growth", 0, 15_000, GROWTH)?,
        cash_growth: within(body, "cash_growth", 0, 15_000, GROWTH)?,
        home_growth: within(body, "home_growth", 0, 15_000, GROWTH)?,
        inflation: within(body, "inflation", 0, 10_000, "Inflation must be 0 to 10%.")?,
        loan_rate: within(
            body,
            "loan_rate",
            0,
            20_000,
            "A loan's rate must be 0 to 20%.",
        )?,
        tax: within(body, "tax", 0, 50_000, "Tax must be 0 to 50%.")?,
        end_age: within(body, "end_age", 30, 120, "A plan can end at age 30 to 120.")?,
        paycheck: within(body, "paycheck", 0, MAX_TARGET, AMOUNT)?,
        income: maybe_within(body, "income", 0, MAX_TARGET, AMOUNT)?,
        costs: maybe_within(body, "costs", 0, MAX_TARGET, AMOUNT)?,
        keep: maybe_within(body, "keep", 0, MAX_TARGET, AMOUNT)?,
        events,
    };
    let words = "Enter the four digits of the year you were born, or leave it empty.";
    let born = maybe_within(body, "born", this_year - 120, this_year, words)?;
    let db = app.db();
    if plan.id.is_none() && forecast::plans(&db)?.len() >= MAX_PLANS {
        return refuse(
            409,
            "You have 4 plans, which is the most there can be. Remove one first.",
        );
    }
    match forecast::save(&db, &plan, born)? {
        Some(id) => Ok(obj([("id", id.into())])),
        None => refuse(404, "That plan is gone. Reload the page."),
    }
}

/// removes a forecast plan.
fn remove_plan(app: &App, body: &Json) -> Answer {
    let Some(id) = body.get("id").int() else {
        return refuse(400, "The request was missing something.");
    };
    forecast::remove(&app.db(), id)?;
    Ok(obj([("ok", true.into())]))
}

/// chooses which accounts every forecast leaves out.
fn skip_accounts(app: &App, body: &Json) -> Answer {
    let off = match body.get("off") {
        Json::Arr(list) => list.iter().map(Json::str).collect::<Option<Vec<&str>>>(),
        _ => None,
    };
    let Some(off) = off else {
        return refuse(400, "The request was missing something.");
    };
    if !forecast::skip(&app.db(), &off)? {
        return refuse(400, "One of those accounts is gone. Reload the page.");
    }
    Ok(obj([("ok", true.into())]))
}

/// removes a savings goal.
fn remove_goal(app: &App, body: &Json) -> Answer {
    let Some(id) = body.get("id").int() else {
        return refuse(400, "The request was missing something.");
    };
    goals::remove(&app.db(), id)?;
    Ok(obj([("ok", true.into())]))
}

/// one of the loans on a bill.
fn loan_part(part: &Json) -> Result<loans::Part, Refusal> {
    let name = part.get("name").str().unwrap_or_default().trim();
    if name.chars().count() > MAX_NAME || name.contains(char::is_control) {
        return refuse(400, "A name can have up to 40 characters.");
    }
    let balance = match part.get("balance").int() {
        Some(cents) if (0..=MAX_OWED).contains(&cents) => cents,
        _ => return refuse(400, "What's owed must be between $0 and $10,000,000."),
    };
    let rate = match part.get("rate") {
        Json::Null => 0,
        rate => match rate.int() {
            Some(rate) if (0..=MAX_RATE).contains(&rate) => rate,
            _ => return refuse(400, "The interest rate must be between 0% and 100%."),
        },
    };
    let due = match part.get("due") {
        Json::Null => None,
        due => match due.int() {
            Some(cents) if (0..=MAX_OWED).contains(&cents) => Some(cents),
            _ => return refuse(400, "A share must be between $0 and $10,000,000."),
        },
    };
    Ok(loans::Part {
        name: name.to_string(),
        balance,
        rate,
        due,
    })
}

/// adds a loan by hand, or changes one.
fn save_loan(app: &App, body: &Json) -> Answer {
    let name = typed_name(body)?;
    let mut parts = Vec::new();
    for part in body.get("parts").items() {
        parts.push(loan_part(part)?);
    }
    if parts.is_empty() || parts.len() > MAX_LOANS {
        return refuse(400, "Enter between 1 and 20 loans.");
    }
    if parts.iter().any(|part| part.due.is_some()) && parts.iter().any(|part| part.due.is_none()) {
        return refuse(
            400,
            "Say what every loan gets of the payment, or none of them.",
        );
    }
    if parts.iter().map(|part| part.balance).sum::<i64>() > MAX_OWED {
        return refuse(400, "What's owed can't be more than $10,000,000.");
    }
    let id = body.get("id").str().unwrap_or_default();
    let today = local_now().0;
    let db = app.db();
    let known = loans::all(&db)?;
    let old = known.iter().find(|loan| loan.id == id);
    if !id.is_empty() && old.is_none() {
        return refuse(404, "That loan is gone. Reload the page.");
    }
    if id.is_empty() && known.len() >= MAX_LOANS {
        return refuse(
            409,
            "You have 20 loans, which is the most there can be. Remove one first.",
        );
    }
    let as_of = match body.get("as_of").str().and_then(parse) {
        // a loan left alone for years can still be renamed
        Some(day) if old.is_some_and(|old| old.as_of == day) => day,
        Some(day) if (today - MAX_LOAN_DAYS..=today).contains(&day) => day,
        _ => return refuse(400, "Pick a date in the last two years."),
    };
    let pays = match body.get("pays") {
        Json::Null => None,
        pays => Some((
            field(pays, "account")?.to_string(),
            field(pays, "payee")?.to_string(),
        )),
    };
    if let Some((account, payee)) = &pays {
        if known.iter().any(|loan| loan.id != id && loan.pays == pays) {
            return refuse(409, "Those payments already go to another loan.");
        }
        if !loans::has_paid(&db, account, payee)? {
            return refuse(400, "That account has no payments like that.");
        }
    }
    let loan = Loan {
        id: id.to_string(),
        name: name.to_string(),
        as_of,
        parts,
        pays,
    };
    loans::save(&db, &loan, today)?;
    Ok(obj([("ok", true.into())]))
}

/// removes a loan entered by hand.
fn remove_loan(app: &App, body: &Json) -> Answer {
    loans::remove(&app.db(), field(body, "id")?)?;
    Ok(obj([("ok", true.into())]))
}

/// one thing that comes or goes every month in an account entered by hand.
fn held_monthly(one: &Json) -> Result<Monthly, Refusal> {
    let name = one.get("name").str().unwrap_or_default().trim();
    if name.chars().count() > MAX_NAME || name.contains(char::is_control) {
        return refuse(400, "A name can have up to 40 characters.");
    }
    let day = match one.get("day").int() {
        // the end of the month can be named too, up to five days before it's over
        Some(day) if (1..=31).contains(&day) || (-5..=-1).contains(&day) => day,
        _ => return refuse(400, "A monthly change needs a day of the month."),
    };
    let size = match (one.get("rate"), one.get("of").str()) {
        (Json::Null, _) => match one.get("amount").int() {
            Some(cents) if cents != 0 && (-MAX_LIMIT..=MAX_LIMIT).contains(&cents) => {
                Size::Set(cents)
            }
            _ => return refuse(400, "A monthly change needs an amount up to $1,000,000."),
        },
        (rate, of) => match rate.int() {
            Some(rate) if rate != 0 && (-MAX_RATE..=MAX_RATE).contains(&rate) => match of {
                Some(account) => Size::Of(account.to_string(), rate),
                None => Size::Yearly(rate),
            },
            _ => return refuse(400, "A rate must be between -100% and 100%, and not 0."),
        },
    };
    Ok(Monthly {
        name: name.to_string(),
        size,
        day,
    })
}

/// adds an account by hand, or changes one.
fn save_held(app: &App, body: &Json) -> Answer {
    let name = typed_name(body)?;
    let kind = field(body, "kind")?;
    if !held::is_kind(kind) {
        return refuse(400, "Pick what kind of account it is.");
    }
    let id = body.get("id").str().unwrap_or_default();
    let balance = match body.get("balance") {
        // only a rename. without this it would look like you checked the balance today
        Json::Null if !id.is_empty() => None,
        balance => {
            let cents = match balance.int() {
                Some(cents) if (0..=MAX_TARGET).contains(&cents) => cents,
                _ => return refuse(400, "A balance must be between $0 and $100,000,000."),
            };
            let today = local_now().0;
            match body.get("as_of").str().and_then(parse) {
                Some(day) if (today - MAX_HELD_DAYS..=today).contains(&day) => Some((day, cents)),
                _ => return refuse(400, "Pick a date in the last ten years."),
            }
        }
    };
    let mut monthly = Vec::new();
    for one in body.get("monthly").items() {
        monthly.push(held_monthly(one)?);
    }
    if monthly.len() > MAX_MONTHLY {
        return refuse(400, "An account can have up to 10 monthly changes.");
    }
    let db = app.db();
    let known = held::all(&db)?;
    if !id.is_empty() && !known.iter().any(|known| known == id) {
        return refuse(404, "That account is gone. Reload the page.");
    }
    if id.is_empty() && known.len() >= MAX_HELD {
        return refuse(
            409,
            "You've added 20 accounts, which is the most there can be. Remove one first.",
        );
    }
    for one in &monthly {
        if let Size::Of(account, _) = &one.size {
            let sql = "SELECT 1 FROM accounts WHERE id = ?1 AND id <> ?2
                AND type NOT IN ('credit', 'loan')";
            if db
                .rows(sql, &[account.as_str().into(), id.into()])?
                .is_empty()
            {
                return refuse(400, "A fee can't go by that account. Pick another one.");
            }
        }
    }
    let account = Held {
        id,
        name,
        kind,
        balance,
        monthly,
    };
    held::save(&db, &account, local_now().0)?;
    Ok(obj([("ok", true.into())]))
}

/// removes an account entered by hand, never a bank's own.
fn remove_held(app: &App, body: &Json) -> Answer {
    let id = field(body, "id")?;
    let db = app.db();
    if !held::all(&db)?.iter().any(|known| known == id) {
        return refuse(404, "That account is gone. Reload the page.");
    }
    held::remove(&db, id)?;
    Ok(obj([("ok", true.into())]))
}

/// sets or removes the monthly limit of a group or of one category.
fn set_limit(app: &App, body: &Json) -> Answer {
    let group = field(body, "group")?;
    let db = app.db();
    if !Names::load(&db)?.can_limit(group) {
        return refuse(400, "A limit needs a spending group or category.");
    }
    let amount = match body.get("amount") {
        Json::Null => None,
        amount => match amount.int() {
            Some(cents) if (1..=MAX_LIMIT).contains(&cents) => Some(cents),
            _ => return refuse(400, "A limit must be between $0.01 and $1,000,000."),
        },
    };
    plan::set_limit(&db, group, amount)?;
    Ok(obj([("ok", true.into())]))
}

/// says what an account is for. null goes back to the bank's word.
fn set_type(app: &App, body: &Json) -> Answer {
    let account = field(body, "account")?;
    let subtype = match body.get("type") {
        Json::Null => None,
        subtype => match subtype.str() {
            Some(name @ ("checking" | "savings" | "retirement" | "brokerage" | "hsa")) => {
                Some(name)
            }
            _ => return refuse(400, "That isn't a type an account can have."),
        },
    };
    if !set_subtype(&app.db(), account, subtype)? {
        return refuse(404, "This account can't have that type.");
    }
    Ok(obj([("ok", true.into())]))
}

/// confirms or rejects a suggested transfer.
fn decide_transfer(app: &App, body: &Json) -> Answer {
    let (out_id, in_id) = (field(body, "out_id")?, field(body, "in_id")?);
    let status = if body.get("same").is_true() {
        "matched"
    } else {
        "rejected"
    };
    let db = app.db();
    let changed = db.atomic(|| {
        let sql = "UPDATE transfers SET status = ?
            WHERE out_id = ? AND in_id = ? AND status = 'suggested'";
        let changed = db.run(sql, &[status.into(), out_id.into(), in_id.into()])?;
        match_transfers(&db)?;
        Ok(changed)
    })?;
    match changed {
        0 => refuse(409, "That suggestion has changed. Reload the page."),
        _ => Ok(obj([("ok", true.into())])),
    }
}

/// the local model, whether its server answers right now, and whether its work is going well.
/// looking can take a few seconds when that machine is off.
fn ai_status(app: &App) -> Json {
    let Some(ai) = app.ai() else {
        return obj([
            ("url", "".into()),
            ("model", Json::Null),
            ("up", false.into()),
            ("models", Json::Arr(vec![])),
            ("error", "".into()),
        ]);
    };
    let found = app.knock(&ai);
    let error = match &found {
        Err(error) => error.clone(),
        Ok(models) if !ai.is_among(models) => format!(
            "{} isn't installed there. Run: ollama pull {}",
            ai.model, ai.model
        ),
        Ok(_) => app.ai_error(),
    };
    let up = found.is_ok();
    let models = found.unwrap_or_default().into_iter().map(Json::from);
    obj([
        ("url", ai.url.into()),
        ("model", ai.model.into()),
        ("up", up.into()),
        ("models", models.collect::<Vec<_>>().into()),
        ("error", error.into()),
    ])
}

/// connects a local model, or turns it off when the address is empty. it is saved even if its
/// server doesn't answer, because that machine may only be asleep.
fn set_ai(app: &App, body: &Json) -> Answer {
    let [url, model] = ["url", "model"].map(|name| body.get(name).str().unwrap_or_default().trim());
    let ai = if url.is_empty() {
        None
    } else {
        match Ollama::new(url, if model.is_empty() { MODEL } else { model }) {
            Ok(ai) => Some(ai),
            Err(reason) => return refuse(400, &format!("{reason}.")),
        }
    };
    ai::choose(&app.db(), &app.config, ai.as_ref())?;
    match &ai {
        Some(ai) => println!("🧠 AI: using {} at {}", ai.model, ai.url),
        None => println!("🧠 AI: turned off"),
    }
    app.set_ai(ai);
    Ok(ai_status(app))
}

/// turns the guesses on screen into lasting rules.
fn accept_guesses(app: &App, body: &Json) -> Answer {
    let db = app.db();
    let kept = db.atomic(|| {
        let mut kept = 0;
        for guess in body.get("guesses").items() {
            let (id, category) = (guess.get("id").str(), guess.get("category").str());
            // only what the person saw: a guess that changed since is left for them to check
            kept += db.run(
                "INSERT INTO rules SELECT merchant_key, category FROM ledger
                    WHERE id = ? AND category = ? AND guessed ON CONFLICT DO NOTHING",
                &[
                    id.unwrap_or_default().into(),
                    category.unwrap_or_default().into(),
                ],
            )?;
        }
        Ok(kept)
    })?;
    Ok(obj([("kept", (kept as i64).into())]))
}

/// answers a question. the model only picks the search, and the database does the sums.
fn ask(app: &App, body: &Json) -> Answer {
    let question = field(body, "question")?;
    if question.chars().count() > MAX_QUESTION {
        return refuse(400, "That question is too long.");
    }
    let Some(ai) = app.ai() else {
        return refuse(
            404,
            "Questions need a local model. Connect one in Settings.",
        );
    };
    let names = Names::load(&app.db())?;
    match understand(&ai, question, local_now().0, &names) {
        Ok(Some(search)) => Ok(report::answer(&app.db(), &search, &names)?),
        Ok(None) => refuse(
            400,
            "I couldn't turn that into a search. Try a store or category and a time, like \u{201c}coffee since October\u{201d}.",
        ),
        Err(error) => {
            eprintln!("❌ ERROR: ai: {error}");
            refuse(
                502,
                "The local model didn't answer. Check that Ollama is running.",
            )
        }
    }
}

/// a connected bank's encrypted token.
fn stored_token(app: &App, item: &str) -> Result<String, Refusal> {
    let sql = "SELECT token FROM items WHERE id = ? AND status NOT IN ('disconnected', 'manual')";
    let sealed = app
        .db()
        .rows(sql, &[item.into()])?
        .first()
        .map(|row| row.text(0));
    match sealed {
        Some(sealed) => Ok(open(&app.config.token_key, item, &sealed)?),
        None => refuse(404, "That bank isn't connected."),
    }
}

/// opens a bank sign-in, for a new bank or to repair one.
fn start_link(app: &App, body: &Json) -> Answer {
    if app.config.demo {
        return refuse(
            400,
            "Demo mode can't connect real banks. Set DEMO=off for that.",
        );
    }
    let item = body.get("bank").str().unwrap_or_default();
    let existing = if item.is_empty() {
        None
    } else {
        Some(stored_token(app, item)?)
    };
    let is_balance = item.is_empty() && body.get("only").str() == Some("balance");
    let token = link_token(&need_access(app)?, existing.as_deref(), is_balance)?;
    // kept here so the sign-in can resume after the bank sends the browser back
    let pending = obj([
        ("token", token.as_str().into()),
        ("bank", item.into()),
        ("balance", is_balance.into()),
        ("until", (unix_now() + LINK_LIFETIME).into()),
    ]);
    set_meta(&app.db(), "link", &pending.to_string())?;
    Ok(obj([("token", token.into())]))
}

/// the sign-in that was started last.
fn stored_link(app: &App) -> Result<Json, Refusal> {
    let stored = meta(&app.db(), "link")?.and_then(|text| Json::parse(&text).ok());
    let Some(link) = stored else {
        return refuse(404, "No bank sign-in is in progress.");
    };
    match link.get("until").int() {
        Some(until) if until > unix_now() => Ok(link),
        _ => refuse(404, "That bank sign-in has expired. Start again."),
    }
}

/// lets /connect pick up where it left off.
fn pending_link(app: &App) -> Answer {
    Ok(obj([("token", stored_link(app)?.get("token").clone())]))
}

/// stores a newly linked bank, or marks a repaired one healthy, then syncs it.
fn finish_link(app: &Arc<App>, body: &Json) -> Answer {
    let link = stored_link(app)?;
    let repaired = link.get("bank").str().unwrap_or_default();
    let item = if repaired.is_empty() {
        // plaid can't limit that sign-in to one place, so anything else is turned away here
        let is_health = body.get("institution_id").str() == Some(HEALTH_EQUITY);
        if link.get("balance").is_true() && !is_health {
            return refuse(
                400,
                "That sign-in is only for HealthEquity. Use Connect a bank for the others.",
            );
        }
        add_bank(app, body)?
    } else {
        let sql = "UPDATE items SET status = 'ok', error = '' WHERE id = ?";
        app.db().run(sql, &[repaired.into()])?;
        repaired.to_string()
    };
    app.db().run("DELETE FROM meta WHERE key = 'link'", &[])?;
    // old transactions can take minutes, so don't hold the page up
    let app = Arc::clone(app);
    thread::spawn(move || {
        if let Err(error) = app.sync_next(&item) {
            eprintln!("❌ ERROR: first sync: {error}");
        }
    });
    Ok(obj([("ok", true.into())]))
}

/// exchanges the sign-in for a stored, encrypted token.
fn add_bank(app: &App, body: &Json) -> Result<String, Refusal> {
    let public_token = field(body, "public_token")?;
    let institution = body.get("institution_id").str().unwrap_or_default();
    let name = body.get("name").str().unwrap_or("Bank");
    let known = "SELECT a.mask FROM accounts a JOIN items i ON i.id = a.item_id
        WHERE i.institution_id = ? AND i.status <> 'disconnected' AND a.mask <> ''";
    let masks = app.db().rows(known, &[institution.into()])?;
    let new_masks = body.get("masks").items();
    // linking the same accounts twice would count every purchase twice
    if new_masks
        .iter()
        .any(|new| masks.iter().any(|old| new.str() == Some(&old.text(0))))
    {
        return refuse(
            409,
            "These accounts are already connected. To fix a bank, use Reconnect.",
        );
    }
    let (item, token) = exchange(&need_access(app)?, public_token)?;
    let sealed = seal(&app.config.token_key, &item, &token)?;
    app.db().run(
        "INSERT INTO items (id, institution_id, name, token, created_at) VALUES (?, ?, ?, ?, ?)",
        &[
            item.as_str().into(),
            institution.into(),
            name.into(),
            sealed.into(),
            unix_now().into(),
        ],
    )?;
    println!("🏦 BANK: connected {name}");
    Ok(item)
}

/// ends a connection but keeps its history.
fn disconnect(app: &App, body: &Json) -> Answer {
    let item = field(body, "bank")?;
    // a sync finishing now would mark the bank healthy again
    let _paused = app.pause_sync();
    let token = stored_token(app, item)?;
    if !app.config.demo {
        match remove(&need_access(app)?, &token) {
            Err(error) if error.code != "ITEM_NOT_FOUND" => return Err(error.into()),
            _ => {}
        }
    }
    let sql = "UPDATE items SET status = 'disconnected', token = '', error = '' WHERE id = ?";
    app.db().run(sql, &[item.into()])?;
    Ok(obj([("ok", true.into())]))
}
