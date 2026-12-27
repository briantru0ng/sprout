//! signing in with a code, and staying signed in for a while.

use crate::crypto::{Key, derive, from_hex, open, random, seal, to_hex};
use crate::store::{self, meta, set_meta};
use crate::totp::{SECRET, address, base32, clean, matching_step};
use std::io::{BufRead, Write, stdin, stdout};
use std::process::{Command, Stdio};
use crate::config::Config;
use crate::date::unix_now;
use crate::json::{Json, obj};
use crate::sqlite::Db;

/// signed out after this long without doing anything
const IDLE: i64 = 60 * 60;
/// signed out after this long no matter what
const LIFETIME: i64 = 12 * 60 * 60;
/// wrong codes in a row before the waiting starts
const FREE_TRIES: i64 = 5;
const FIRST_WAIT: i64 = 15 * 60;
const LONGEST_WAIT: i64 = 24 * 60 * 60;
/// how long a setup in the browser stays open
const SETUP: i64 = 10 * 60;
/// wrong codes before a setup has to start over
const SETUP_TRIES: i64 = 10;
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

/// checks a code and starts a session, which works only from devices of this tailscale login.
pub fn sign_in(
    db: &Db,
    config: &Config,
    login: &str,
    device: &str,
    typed: &str,
    now: i64,
) -> Result<Attempt, String> {
    db.atomic(|| match verify(db, config, login, typed, now)? {
        Some(problem) => Ok(problem),
        None => begin(db, login, device, now).map(Attempt::Welcome),
    })
}

/// checks a code and uses it up, counting wrong ones. nothing when it's right. the caller
/// makes it one step with whatever comes next.
fn verify(
    db: &Db,
    config: &Config,
    login: &str,
    typed: &str,
    now: i64,
) -> Result<Option<Attempt>, String> {
    let sql =
        "SELECT secret, last_step, failures, locked_until FROM authenticators WHERE login = ?";
    let rows = db.rows(sql, &[login.into()])?;
    let Some(row) = rows.first() else {
        return Ok(Some(Attempt::NotSetUp));
    };
    let (secret, last, failures, until) = (row.text(0), row.int(1), row.int(2), row.int(3));
    if until > now {
        return Ok(Some(Attempt::Locked(until - now)));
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
        return Ok(Some(match wait {
            0 => Attempt::Wrong,
            wait => Attempt::Locked(wait),
        }));
    };
    let sql = "UPDATE authenticators SET failures = 0, locked_until = 0, last_step = ?
        WHERE login = ?";
    db.run(sql, &[step.into(), login.into()])?;
    Ok(None)
}

/// starts a session and returns its token.
fn begin(db: &Db, login: &str, device: &str, now: i64) -> Result<String, String> {
    db.run(
        "DELETE FROM sessions WHERE created_at <= ? OR used_at <= ?",
        &[(now - LIFETIME).into(), (now - IDLE).into()],
    )?;
    let token = to_hex(&random::<32>()?);
    let stored = fingerprint(&token)?.ok_or("the new session is damaged")?;
    db.run(
        "INSERT INTO sessions (id, login, created_at, used_at, device) VALUES (?, ?, ?, ?, ?)",
        &[
            stored.into(),
            login.into(),
            now.into(),
            now.into(),
            device.into(),
        ],
    )?;
    Ok(token)
}

/// true when the token is a live session of this login, used from where it began. also counts as using it.
pub fn is_signed_in(
    db: &Db,
    login: &str,
    device: &str,
    token: &str,
    now: i64,
) -> Result<bool, String> {
    let Some(stored) = fingerprint(token)? else {
        return Ok(false);
    };
    let sql = "SELECT created_at, used_at FROM sessions WHERE id = ? AND login = ? AND device = ?";
    let values = [stored.as_str().into(), login.into(), device.into()];
    let rows = db.rows(sql, &values)?;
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
    let logins = config.all_logins();
    let found = logins.iter().find(|login| **login == wanted);
    found.copied().ok_or_else(|| {
        let from = if config.demo {
            "in demo mode, use"
        } else {
            "ALLOWED_LOGINS and SEPARATE_LOGINS have"
        };
        format!("{wanted} can't use sprout. {from} {}", logins.join(", "))
    })
}

/// opens the database of a login a command names.
fn open_for<'a>(config: &'a Config, login: &str) -> Result<(Db, &'a str), String> {
    let login = known(config, login)?;
    let (path, key) = config.database_of(login).ok_or("that login has no space")?;
    Ok((store::open(path, key)?, login))
}

/// a qr code as rows of 1 and 0, for the page to draw. none when qrencode can't run.
fn squares(text: &str) -> Option<Vec<String>> {
    let mut child = Command::new("qrencode")
        .args(["-t", "ASCII", "-m", "0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // through stdin for the same reason as below. dropped after, so qrencode sees the end
    let sent = child.stdin.take()?.write_all(text.as_bytes());
    let output = child.wait_with_output().ok()?;
    sent.ok()?;
    // each square is two characters wide
    let row = |line: &str| {
        let dark = line.bytes().step_by(2).map(|b| b == b'#');
        dark.map(|dark| if dark { '1' } else { '0' }).collect()
    };
    let text = String::from_utf8(output.stdout).ok()?;
    let rows: Vec<String> = text.lines().map(row).collect();
    (output.status.success() && !rows.is_empty()).then_some(rows)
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

/// saves an authenticator in place of any earlier one, and ends every session it had.
fn keep(db: &Db, login: &str, sealed: &str, step: i64) -> Result<(), String> {
    db.run(
        "INSERT OR REPLACE INTO authenticators VALUES (?, ?, ?, 0, 0)",
        &[login.into(), sealed.into(), step.into()],
    )?;
    db.run("DELETE FROM sessions WHERE login = ?", &[login.into()])?;
    // a setup left open in a browser must not undo this one
    db.run("DELETE FROM meta WHERE key = 'setup'", &[])
        .map(|_| ())
}

/// true when a person may set up their own authenticator with nothing but their tailscale
/// login: their space has none yet, and no bank whose data that could expose.
pub fn is_unclaimed(db: &Db, login: &str) -> Result<bool, String> {
    let has_banks = !db.rows("SELECT 1 FROM items LIMIT 1", &[])?.is_empty();
    Ok(!has_banks && !is_enrolled(db, login)?)
}

/// how a setup in the browser went.
pub enum Setup<T> {
    Done(T),
    /// the code from the authenticator in use wasn't accepted
    Refused(Attempt),
    /// this login has to sign in, or ask whoever runs the server
    NotAllowed,
    /// nothing is being set up, or it took too long
    Expired,
}

/// starts setting up an authenticator in the browser. the first one needs nothing more, and
/// replacing one needs a session and a code from the one in use.
pub fn start_setup(
    db: &Db,
    config: &Config,
    login: &str,
    is_signed_in: bool,
    typed: &str,
    now: i64,
) -> Result<Setup<Json>, String> {
    let secret = random::<SECRET>()?;
    let sealed = seal(&config.token_key, &label(login), &to_hex(&secret))?;
    let refused = db.atomic(|| {
        let is_first = is_unclaimed(db, login)?;
        if !is_first {
            if !is_signed_in {
                return Ok(Some(Setup::NotAllowed));
            }
            if let Some(problem) = verify(db, config, login, typed, now)? {
                return Ok(Some(Setup::Refused(problem)));
            }
        }
        let setup = obj([
            ("secret", sealed.as_str().into()),
            ("until", (now + SETUP).into()),
            ("first", is_first.into()),
            ("tries", 0.into()),
        ]);
        set_meta(db, "setup", &setup.to_string())?;
        Ok(None)
    })?;
    if let Some(refused) = refused {
        return Ok(refused);
    }
    let address = address(login, &secret);
    let rows = squares(&address).unwrap_or_default();
    let rows: Vec<Json> = rows.iter().map(|row| row.as_str().into()).collect();
    Ok(Setup::Done(obj([
        ("squares", rows.into()),
        ("address", address.into()),
        ("secret", base32(&secret).into()),
    ])))
}

/// saves the authenticator once a code from it works, and signs the person in.
pub fn finish_setup(
    db: &Db,
    config: &Config,
    login: &str,
    device: &str,
    is_signed_in: bool,
    typed: &str,
    now: i64,
) -> Result<Setup<String>, String> {
    db.atomic(|| {
        let stored = meta(db, "setup")?.and_then(|text| Json::parse(&text).ok());
        let Some(setup) = stored else {
            return Ok(Setup::Expired);
        };
        let tries = setup.get("tries").int().unwrap_or(SETUP_TRIES);
        if setup.get("until").int().is_none_or(|until| until <= now) || tries >= SETUP_TRIES {
            return Ok(Setup::Expired);
        }
        // checked again, because someone may have finished another setup in the meantime
        let is_allowed = if setup.get("first").is_true() {
            is_unclaimed(db, login)?
        } else {
            is_signed_in
        };
        if !is_allowed {
            return Ok(Setup::NotAllowed);
        }
        let sealed = setup.get("secret").str().unwrap_or_default();
        let secret = from_hex(&open(&config.token_key, &label(login), sealed)?)
            .ok_or("the authenticator secret is damaged")?;
        let step = match clean(typed) {
            Some(code) => matching_step(&secret, &code, now, 0)?,
            None => None,
        };
        let Some(step) = step else {
            let setup = obj([
                ("secret", sealed.into()),
                ("until", setup.get("until").clone()),
                ("first", setup.get("first").clone()),
                ("tries", (tries + 1).into()),
            ]);
            set_meta(db, "setup", &setup.to_string())?;
            return Ok(Setup::Refused(Attempt::Wrong));
        };
        keep(db, login, sealed, step)?;
        begin(db, login, device, now).map(Setup::Done)
    })
}

/// sets up an authenticator app from the server's terminal, replacing any earlier one.
/// nothing changes until a code from the new one works.
pub fn enroll(config: &Config, login: &str) -> Result<(), String> {
    let (db, login) = open_for(config, login)?;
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
            db.atomic(|| keep(&db, login, &sealed, step))?;
            println!("✅ SUCCESS: {login} can sign in with the next code the app shows");
            return Ok(());
        }
        println!("That code doesn't match. If it keeps happening, check this server's clock.");
    }
    Err("no code matched, so nothing was changed".into())
}

/// ends the wait after too many wrong codes.
pub fn unlock(config: &Config, login: &str) -> Result<(), String> {
    let (db, login) = open_for(config, login)?;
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
