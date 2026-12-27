//! pulls new data from plaid, nightly and on request.

use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use crate::plaid::{Changes, HEALTH_EQUITY, PlaidError, accounts, changes, live_accounts};
use crate::store::{meta, save_sync, set_meta};
use crate::date::{local_now, unix_now};
use std::time::{Duration, Instant};
use crate::config::Config;
use crate::loans::refresh;
use crate::held;
use crate::ollama::{NO_ANSWER, Ollama};
use crate::crypto::open;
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

/// what every thread shares.
pub struct App {
    pub config: Config,
    db: Mutex<Db>,
    /// held for a whole sync, so two can't run at once
    syncing: Mutex<()>,
    /// the local model in use, if there is one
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

impl App {
    /// bundles the settings and database.
    pub fn new(config: Config, db: Db, ai: Option<Ollama>) -> App {
        App {
            ai: Mutex::new(ai),
            knocked: Mutex::default(),
            config,
            db: Mutex::new(db),
            syncing: Mutex::new(()),
            ai_error: Mutex::default(),
        }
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

    /// waits for any running sync to end, then keeps others out while the guard lives.
    pub fn pause_sync(&self) -> MutexGuard<'_, ()> {
        self.syncing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// syncs the given connections, or all of them. none if a sync is already running.
    pub fn sync(&self, only: Option<&str>) -> Result<Option<Outcome>, String> {
        let _running = match self.syncing.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(broken)) => broken.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(None),
        };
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
        Ok(Some(outcome))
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
        } else if institution == HEALTH_EQUITY {
            let nothing = Changes {
                complete: true,
                ..Changes::default()
            };
            (nothing, live_accounts(&self.config, &token)?)
        } else {
            let changed = changes(&self.config, &token, cursor)?;
            (changed, accounts(&self.config, &token)?)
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

/// runs forever, starting syncs when they are due.
pub fn schedule(app: &App) {
    let mut wait_until: Option<Instant> = None;
    loop {
        if let Err(error) = tick(app, &mut wait_until) {
            eprintln!("❌ ERROR: scheduler: {error}");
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
