//! pulls new data from plaid, nightly and on request.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use crate::plaid::{Access, Changes, HEALTH_EQUITY, PlaidError, accounts, changes, live_accounts};
use crate::store::{meta, save_sync, set_meta};
use crate::date::{local_now, unix_now};
use std::time::{Duration, Instant};
use crate::config::Config;
use crate::loans::refresh;
use crate::held;
use crate::ollama::{NO_ANSWER, Ollama};
use crate::json::{Json, obj};
use crate::crypto::{open, seal};
use crate::sqlite::Db;
use crate::demo;
use std::thread;

/// after linking, plaid needs a few minutes to load old transactions
const BACKFILL_EVERY: i64 = 3 * 60;
/// stop chasing a bank that never finishes, the nightly run still covers it
const BACKFILL_FOR: i64 = 6 * 60 * 60;
/// wait this long before retrying a nightly run that hit an outage
const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);

/// how long to believe whether the local model's server is up
const KNOCK_EVERY: Duration = Duration::from_secs(20);

/// a look at the local model's server: when, which one, and its models or why there are none.
type Knock = (Instant, Ollama, Result<Vec<String>, String>);

/// ties saved plaid keys to their purpose, so nothing else encrypted can pass for them
const KEYS: &str = "plaid keys";

/// work that only one space may do at a time, because it takes most of the memory there is.
#[derive(Default)]
pub struct Turns {
    /// held for a whole sync
    syncing: Mutex<()>,
    /// held while a csv is built
    exporting: Mutex<()>,
}

/// one space: a database, and who it belongs to. a request only ever gets the space of the
/// person asking, so nothing past that point has to keep people apart.
pub struct App {
    pub config: Arc<Config>,
    /// the one person this space belongs to, or none for the main space
    pub owner: Option<String>,
    db: Mutex<Db>,
    turns: Arc<Turns>,
    /// the local model this space uses, if there is one
    ai: Mutex<Option<Ollama>>,
    /// why the local model isn't working, empty when it is
    ai_error: Mutex<String>,
    /// the last look at its server
    knocked: Mutex<Option<Knock>>,
}

/// how a sync went.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub updated: usize,
    pub failed: usize,
    /// at least one failure may fix itself
    pub retry: bool,
}

/// every space on this server.
pub struct Spaces {
    pub main: Arc<App>,
    pub separate: Vec<Arc<App>>,
}

impl Spaces {
    /// opens every database.
    pub fn open(config: Config) -> Result<Spaces, String> {
        let (config, turns) = (Arc::new(config), Arc::new(Turns::default()));
        let app = |owner: Option<String>, path: &str, key| {
            let db = crate::store::open(path, key)?;
            Ok::<_, String>(Arc::new(App {
                ai: Mutex::new(crate::ai::chosen(&db, &config)?),
                knocked: Mutex::default(),
                config: Arc::clone(&config),
                owner,
                db: Mutex::new(db),
                turns: Arc::clone(&turns),
                ai_error: Mutex::default(),
            }))
        };
        let main = app(None, &config.database, &config.database_key)?;
        let mut separate = Vec::new();
        for own in &config.separate {
            let space = app(Some(own.login.clone()), &own.database, &own.key);
            separate.push(space.map_err(|e| format!("the space of {}: {e}", own.login))?);
            // the file name doesn't say whose it is, so this does
            println!("👤 SPACE: {} has {}", own.login, own.database);
        }
        Ok(Spaces { main, separate })
    }

    /// the space a login belongs to, or nothing if it may not use the app.
    pub fn of(&self, login: &str) -> Option<&Arc<App>> {
        if self.main.config.logins.iter().any(|known| known == login) {
            return Some(&self.main);
        }
        let owned = |app: &&Arc<App>| app.owner.as_deref() == Some(login);
        self.separate.iter().find(owned)
    }

    /// all of them, the main one first.
    pub fn all(&self) -> impl Iterator<Item = &Arc<App>> {
        std::iter::once(&self.main).chain(&self.separate)
    }
}

impl App {
    /// the plaid account this space uses: the one in the settings for the main space, and the
    /// person's own for a separate one. none until they've entered it.
    pub fn access(&self) -> Result<Option<Access<'_>>, String> {
        let config = &*self.config;
        if self.owner.is_none() {
            return Ok(Some(Access {
                config,
                client: config.plaid_client.clone(),
                secret: config.plaid_secret.clone(),
            }));
        }
        let Some(sealed) = meta(&self.db(), "plaid")? else {
            return Ok(None);
        };
        let keys = Json::parse(&open(&config.token_key, KEYS, &sealed)?)
            .map_err(|_| "the saved plaid keys are damaged")?;
        let part = |name: &str| keys.get(name).str().unwrap_or_default().to_string();
        Ok(Some(Access {
            config,
            client: part("client"),
            secret: part("secret"),
        }))
    }

    /// saves the plaid account of a separate space, encrypted.
    pub fn save_access(&self, access: &Access) -> Result<(), String> {
        let keys = obj([
            ("client", access.client.as_str().into()),
            ("secret", access.secret.as_str().into()),
        ]);
        let sealed = seal(&self.config.token_key, KEYS, &keys.to_string())?;
        set_meta(&self.db(), "plaid", &sealed)
    }

    /// waits for a turn to build a csv.
    pub fn export_turn(&self) -> MutexGuard<'_, ()> {
        let turn = self.turns.exporting.lock();
        turn.unwrap_or_else(PoisonError::into_inner)
    }

    /// the database. a panic elsewhere rolls back in sqlite, so the lock stays usable.
    pub fn db(&self) -> MutexGuard<'_, Db> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// the local model in use, if there is one.
    pub fn ai(&self) -> Option<Ollama> {
        self.ai
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// switches to another local model, or to none.
    pub fn set_ai(&self, ai: Option<Ollama>) {
        *self.ai.lock().unwrap_or_else(PoisonError::into_inner) = ai;
        self.set_ai_error("");
        *self.knocked.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// the models on a server, or why it can't be reached. every page asks this, so the answer
    /// is kept for a moment, and only one thread at a time goes to look.
    pub fn knock(&self, ai: &Ollama) -> Result<Vec<String>, String> {
        let mut last = self.knocked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, whose, found)) = &*last
            && whose.url == ai.url
            && at.elapsed() < KNOCK_EVERY
        {
            return found.clone();
        }
        let found = ai.models();
        // it was off and is back. without the error the worker tries again at once. a server that
        // was up all along is only slow, and gets its full rest
        let was_up = matches!(&*last, Some((_, _, Ok(_))));
        if found.is_ok() && !was_up && self.ai_error().starts_with(NO_ANSWER) {
            self.set_ai_error("");
        }
        *last = Some((Instant::now(), ai.clone(), found.clone()));
        found
    }

    /// why the local model isn't working, empty when it is.
    pub fn ai_error(&self) -> String {
        self.ai_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// notes how the local model is doing.
    pub fn set_ai_error(&self, error: &str) {
        *self.ai_error.lock().unwrap_or_else(PoisonError::into_inner) = error.to_string();
    }

    /// waits for any running sync to end, in any space, then keeps others out while the guard lives.
    pub fn pause_sync(&self) -> MutexGuard<'_, ()> {
        self.turns
            .syncing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// syncs the given connection, or all of them. none if a sync is already running, here or
    /// in another space.
    pub fn sync(&self, only: Option<&str>) -> Result<Option<Outcome>, String> {
        let _running = match self.turns.syncing.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(broken)) => broken.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(None),
        };
        self.sync_now(only).map(Some)
    }

    /// syncs one connection as soon as no other sync is running.
    pub fn sync_next(&self, only: &str) -> Result<Outcome, String> {
        let _running = self.pause_sync();
        self.sync_now(Some(only))
    }

    /// the sync itself. the caller holds the turn.
    fn sync_now(&self, only: Option<&str>) -> Result<Outcome, String> {
        let items = self.db().rows(
            "SELECT id, name, token, cursor, institution_id FROM items
                WHERE status NOT IN ('disconnected', 'manual') AND (?1 IS NULL OR id = ?1) ORDER BY created_at",
            &[only.into()],
        )?;
        let mut outcome = Outcome::default();
        for row in &items {
            let (id, name) = (row.text(0), row.text(1));
            match self.sync_item(&id, &row.text(2), &row.text(3), &row.text(4)) {
                Ok(count) => {
                    outcome.updated += 1;
                    println!("✅ SYNC: {name} has {count} new or changed transactions");
                }
                Err(error) => {
                    outcome.failed += 1;
                    outcome.retry |= error.is_temporary();
                    eprintln!(
                        "❌ ERROR: {name} did not sync: {} {}",
                        error.code, error.message
                    );
                    let status = if error.needs_login() {
                        "needs_login"
                    } else {
                        "error"
                    };
                    let sql = "UPDATE items SET status = ?, error = ? WHERE id = ?";
                    let values = [status.into(), error.code.into(), id.into()];
                    self.db().run(sql, &values)?;
                }
            }
        }
        // after the banks, so new payments count. it also adds the day's interest
        refresh(&self.db(), local_now().0)?;
        held::refresh(&self.db(), local_now().0)?;
        Ok(outcome)
    }

    /// syncs one connection. the database is only locked for the final save, so pages
    /// keep loading while plaid is slow.
    fn sync_item(
        &self,
        id: &str,
        token: &str,
        cursor: &str,
        institution: &str,
    ) -> Result<usize, PlaidError> {
        let local = |message: String| PlaidError {
            code: "LOCAL".into(),
            message,
        };
        let token = open(&self.config.token_key, id, token).map_err(local)?;
        let (changed, balances) = if self.config.demo {
            demo::fetch(id, cursor, local_now().0)?
        } else {
            let access = self.access().map_err(local)?;
            let access = access.ok_or_else(|| local("no plaid keys are saved".into()))?;
            if institution == HEALTH_EQUITY {
                let nothing = Changes {
                    complete: true,
                    ..Changes::default()
                };
                (nothing, live_accounts(&access, &token)?)
            } else {
                let changed = changes(&access, &token, cursor)?;
                (changed, accounts(&access, &token)?)
            }
        };
        let (today, now) = (local_now().0, unix_now());
        save_sync(&self.db(), id, &balances, &changed, today, now).map_err(local)?;
        Ok(changed.upserts.len())
    }
}

/// true when tonight's run is due. comparing dates instead of matching the exact minute
/// means a run missed while the machine was off, or skipped by a clock change, still happens.
fn is_due(today: i64, minute: i64, sync_minute: i64, last_run: Option<i64>) -> bool {
    minute >= sync_minute && last_run.is_none_or(|day| day < today)
}

/// runs forever, starting syncs when they are due. each space waits on its own, so an outage
/// at one person's bank doesn't hold up the others.
pub fn schedule(spaces: &Spaces) {
    let mut waits: Vec<Option<Instant>> = spaces.all().map(|_| None).collect();
    loop {
        for (app, wait_until) in spaces.all().zip(&mut waits) {
            if let Err(error) = tick(app, wait_until) {
                eprintln!("❌ ERROR: scheduler: {error}");
            }
        }
        thread::sleep(Duration::from_secs(20));
    }
}

/// one look at the clock.
fn tick(app: &App, wait_until: &mut Option<Instant>) -> Result<(), String> {
    let (today, minute) = local_now();
    let last_run = meta(&app.db(), "nightly")?.and_then(|day| day.parse().ok());
    let waiting = wait_until.is_some_and(|until| Instant::now() < until);
    if !waiting && is_due(today, minute, app.config.sync_minute, last_run) {
        println!("🌙 NIGHTLY: starting the nightly sync");
        if let Some(outcome) = app.sync(None)? {
            if outcome.retry {
                *wait_until = Some(Instant::now() + RETRY_AFTER);
                println!("⏳ RETRY: trying again in 30 minutes");
            } else {
                *wait_until = None;
                set_meta(&app.db(), "nightly", &today.to_string())?;
            }
        }
    }
    let now = unix_now();
    let loading = app.db().rows(
        "SELECT id FROM items WHERE status = 'ok' AND complete = 0
            AND created_at > ? AND COALESCE(synced_at, 0) < ?",
        &[(now - BACKFILL_FOR).into(), (now - BACKFILL_EVERY).into()],
    )?;
    for row in &loading {
        app.sync(Some(&row.text(0)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_due;

    #[test]
    fn runs_once_a_day_and_catches_up() {
        assert!(!is_due(100, 119, 120, Some(99)));
        assert!(is_due(100, 120, 120, Some(99)));
        assert!(!is_due(100, 121, 120, Some(100)));
        // the machine was off at 2am and came back at noon
        assert!(is_due(100, 720, 120, Some(98)));
        assert!(is_due(100, 720, 120, None));
    }
}
