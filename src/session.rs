//! signing in with a code, and staying signed in for a while.

use crate::crypto::{Key, derive, from_hex, open, random, seal, to_hex};
use crate::totp::{SECRET, address, base32, clean, matching_step};
use std::io::{BufRead, Write, stdin, stdout};
use std::process::{Command, Stdio};
use crate::config::Config;
use crate::date::unix_now;
use crate::sqlite::Db;

/// signed out after this long without doing anything
const IDLE: i64 = 60 * 60;
/// signed out after this long no matter what
const LIFETIME: i64 = 12 * 60 * 60;
/// wrong codes in a row before the waiting starts
const FREE_TRIES: i64 = 5;
const FIRST_WAIT: i64 = 15 * 60;
const LONGEST_WAIT: i64 = 24 * 60 * 60;
/// the fixed code in demo mode, where there is nothing real to protect
pub const DEMO_CODE: &str = "000000";

/// how an attempt to sign in went.
#[derive(Debug, PartialEq)]
pub enum Attempt {
    /// the new session's token
    Welcome(String),
    Wrong,
    /// too many wrong codes, with the seconds left to wait
    Locked(i64),
    /// no authenticator is set up for this login
    NotSetUp,
}

/// keeps an authenticator secret from being swapped with a bank token or another login's.
fn label(login: &str) -> String {
    format!("authenticator:{login}")
}

/// what's stored for a session: enough to recognize the token, not enough to use it.
fn fingerprint(token: &str) -> Result<Option<String>, String> {
    let Some(token) = from_hex(token).and_then(|bytes| Key::try_from(bytes).ok()) else {
        return Ok(None);
    };
    Ok(Some(to_hex(&derive(&token, "session")?)))
}

/// how long to wait after this many wrong codes in a row.
fn wait_after(failures: i64) -> i64 {
    match failures - FREE_TRIES {
        ..0 => 0,
        // 7 doublings already pass a day
        extra => (FIRST_WAIT << extra.min(7)).min(LONGEST_WAIT),
    }
}

/// checks a code and starts a session.
pub fn sign_in(
    db: &Db,
    config: &Config,
    login: &str,
    typed: &str,
    now: i64,
) -> Result<Attempt, String> {
    db.atomic(|| {
        let sql =
            "SELECT secret, last_step, failures, locked_until FROM authenticators WHERE login = ?";
        let rows = db.rows(sql, &[login.into()])?;
        let Some(row) = rows.first() else {
            return Ok(Attempt::NotSetUp);
        };
        let (secret, last, failures, until) = (row.text(0), row.int(1), row.int(2), row.int(3));
        if until > now {
            return Ok(Attempt::Locked(until - now));
        }
        let step = match clean(typed) {
            Some(code) if config.demo && secret.is_empty() => (code == DEMO_CODE).then_some(0),
            Some(code) => {
                let secret = open(&config.token_key, &label(login), &secret)?;
                let secret = from_hex(&secret).ok_or("the authenticator secret is damaged")?;
                matching_step(&secret, &code, now, last)?
            }
            None => None,
        };
        let Some(step) = step else {
            let wait = wait_after(failures + 1);
            let sql = "UPDATE authenticators SET failures = failures + 1, locked_until = ?
                WHERE login = ?";
            db.run(sql, &[(now + wait).into(), login.into()])?;
            return Ok(match wait {
                0 => Attempt::Wrong,
                wait => Attempt::Locked(wait),
            });
        };
        let sql = "UPDATE authenticators SET failures = 0, locked_until = 0, last_step = ?
            WHERE login = ?";
        db.run(sql, &[step.into(), login.into()])?;
        db.run(
            "DELETE FROM sessions WHERE created_at <= ? OR used_at <= ?",
            &[(now - LIFETIME).into(), (now - IDLE).into()],
        )?;
        let token = to_hex(&random::<32>()?);
        let stored = fingerprint(&token)?.ok_or("the new session is damaged")?;
        db.run(
            "INSERT INTO sessions VALUES (?, ?, ?, ?)",
            &[stored.into(), login.into(), now.into(), now.into()],
        )?;
        Ok(Attempt::Welcome(token))
    })
}

/// true when the token is a live session of this login. also counts as using it.
pub fn is_signed_in(db: &Db, login: &str, token: &str, now: i64) -> Result<bool, String> {
    let Some(stored) = fingerprint(token)? else {
        return Ok(false);
    };
    let sql = "SELECT created_at, used_at FROM sessions WHERE id = ? AND login = ?";
    let rows = db.rows(sql, &[stored.as_str().into(), login.into()])?;
    let Some(row) = rows.first() else {
        return Ok(false);
    };
    let (created, used) = (row.int(0), row.int(1));
    if now - created >= LIFETIME || now - used >= IDLE {
        return Ok(false);
    }
    // once a minute is precise enough, and spares the disk
    if now - used >= 60 {
        let sql = "UPDATE sessions SET used_at = ? WHERE id = ?";
        db.run(sql, &[now.into(), stored.into()])?;
    }
    Ok(true)
}

/// ends a session.
pub fn sign_out(db: &Db, token: &str) -> Result<(), String> {
    if let Some(stored) = fingerprint(token)? {
        db.run("DELETE FROM sessions WHERE id = ?", &[stored.into()])?;
    }
    Ok(())
}

/// true when this login has an authenticator.
pub fn is_enrolled(db: &Db, login: &str) -> Result<bool, String> {
    let sql = "SELECT 1 FROM authenticators WHERE login = ?";
    Ok(!db.rows(sql, &[login.into()])?.is_empty())
}

/// true while the demo still uses its fixed code.
pub fn has_demo_code(db: &Db, config: &Config) -> Result<bool, String> {
    let sql = "SELECT 1 FROM authenticators WHERE login = 'demo' AND secret = ''";
    Ok(config.demo && !db.rows(sql, &[])?.is_empty())
}

/// the login a command names, if it's one that may use the app.
fn known<'a>(config: &'a Config, login: &str) -> Result<&'a str, String> {
    let wanted = login.trim().to_lowercase();
    let found = config.logins.iter().find(|login| **login == wanted);
    found.map(String::as_str).ok_or_else(|| {
        let from = if config.demo {
            "in demo mode, use"
        } else {
            "ALLOWED_LOGINS has"
        };
        format!(
            "{wanted} can't use sprout. {from} {}",
            config.logins.join(", ")
        )
    })
}

/// draws a qr code in the terminal. the text goes through stdin, since arguments are
/// visible to other processes.
fn draw(text: &str) -> bool {
    let started = Command::new("qrencode")
        .args(["-t", "ANSIUTF8"])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = started else { return false };
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|status| status.success()) && sent
}

/// sets up an authenticator app from the server's terminal, replacing any earlier one.
/// nothing changes until a code from the new one works.
pub fn enroll(db: &Db, config: &Config, login: &str) -> Result<(), String> {
    let login = known(config, login)?;
    let secret = random::<SECRET>()?;
    println!(
        "In Microsoft Authenticator, choose Add account, then Other account, and scan this:\n"
    );
    if !draw(&address(login, &secret)) {
        println!("(couldn't draw the qr code, so add it by hand)");
    }
    println!("\nOr type it in. Account name: Sprout ({login})");
    println!("Secret key: {}\n", base32(&secret));
    for _ in 0..3 {
        print!("6-digit code the app shows now: ");
        let _ = stdout().flush();
        let mut typed = String::new();
        match stdin().lock().read_line(&mut typed) {
            Ok(count) if count > 0 => {}
            _ => break,
        }
        let step = match clean(&typed) {
            Some(code) => matching_step(&secret, &code, unix_now(), 0)?,
            None => None,
        };
        if let Some(step) = step {
            let sealed = seal(&config.token_key, &label(login), &to_hex(&secret))?;
            db.atomic(|| {
                db.run(
                    "INSERT OR REPLACE INTO authenticators VALUES (?, ?, ?, 0, 0)",
                    &[login.into(), sealed.into(), step.into()],
                )?;
                db.run("DELETE FROM sessions WHERE login = ?", &[login.into()])
            })?;
            println!("✅ SUCCESS: {login} can sign in with the next code the app shows");
            return Ok(());
        }
        println!("That code doesn't match. If it keeps happening, check this server's clock.");
    }
    Err("no code matched, so nothing was changed".into())
}

/// ends the wait after too many wrong codes.
pub fn unlock(db: &Db, config: &Config, login: &str) -> Result<(), String> {
    let login = known(config, login)?;
    let sql = "UPDATE authenticators SET failures = 0, locked_until = 0 WHERE login = ?";
    match db.run(sql, &[login.into()])? {
        0 => Err(format!(
            "{login} has no authenticator yet, run sprout enroll {login}"
        )),
        _ => {
            println!("✅ SUCCESS: {login} can try again");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wait_after;

    #[test]
    fn waits_grow_to_a_day() {
        let minutes = |failures| wait_after(failures) / 60;
        assert_eq!([1, 4, 5, 6, 7].map(minutes), [0, 0, 15, 30, 60]);
        assert_eq!([11, 12, 13, 5000].map(minutes), [960, 1440, 1440, 1440]);
    }
}
