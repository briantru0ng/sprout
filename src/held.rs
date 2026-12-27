//! accounts entered by hand, for places plaid can't reach, like an hsa. each is kept as an
//! ordinary account, so net worth, its history and goals count it like any other. its balance is
//! the last one you typed, plus what you said comes and goes each month.

use crate::loans::{BANK, add_bank};
use std::collections::BTreeMap;
use crate::sqlite::Db;
use crate::date::{Day, month_start};

/// plenty for one household
pub const MAX_HELD: usize = 20;
/// a contribution, interest and a few fees fit easily
pub const MAX_MONTHLY: usize = 10;

/// the kinds to choose from, and the type and subtype a bank would report for each. the net worth
/// page sorts by those.
const KINDS: [(&str, &str, &str); 5] = [
    ("health", "investment", "hsa"),
    ("retire", "investment", "retirement"),
    ("invest", "investment", "brokerage"),
    ("cash", "depository", "savings"),
    ("other", "other", ""),
];

/// one account, checked before it gets here.
pub struct Held<'a> {
    /// empty for a new one
    pub id: &'a str,
    pub name: &'a str,
    pub kind: &'a str,
    /// the day and what was in it then, or nothing to leave the balance alone
    pub balance: Option<(Day, i64)>,
    pub monthly: Vec<Monthly>,
}

/// money that comes or goes every month, like a contribution or a fee.
pub struct Monthly {
    /// may be empty
    pub name: String,
    pub size: Size,
    /// the day of the month, or counted from its end: -1 is the last day, -2 the one before
    pub day: i64,
}

/// how much it is each time. negative when it leaves. rates are in thousandths of a percent.
pub enum Size {
    /// cents
    Set(i64),
    /// interest, as a rate a year on the account itself
    Yearly(i64),
    /// a rate a month on another account, like a fee on what is invested elsewhere
    Of(String, i64),
}

impl Monthly {
    /// how much it comes to on a day, in cents. a rate goes by the month that has just ended.
    fn amount(&self, db: &Db, id: &str, day: Day) -> Result<i64, String> {
        let (from, to) = if self.day < 0 {
            // something set for the end of a month is about that month, even a few days early
            (month_start(day, 0), month_start(day, 1))
        } else {
            month_behind(day)
        };
        // the balances of a month added up, divided by all of this
        let (account, rate, parts) = match &self.size {
            Size::Set(amount) => return Ok(*amount),
            Size::Yearly(rate) => (id, *rate, 100_000 * 365),
            Size::Of(account, rate) => (account.as_str(), *rate, 100_000 * (to - from)),
        };
        Ok(rounded(sum_of_days(db, account, from, to)? * rate, parts))
    }

    /// what it came to the last time it was due, to compare with a statement.
    pub fn latest(&self, db: &Db, id: &str, today: Day) -> Result<i64, String> {
        let due = days_after(month_start(today, -1) - 1, self.day, today);
        self.amount(db, id, due.last().copied().unwrap_or(today))
    }
}

/// divides to the nearest cent, the same way for money in and out.
fn rounded(amount: i64, parts: i64) -> i64 {
    (amount.abs() + parts / 2) / parts * amount.signum()
}

/// the month a rate goes by, up to but not including the second day: the one before, or on the
/// last day of a month that month itself.
fn month_behind(day: Day) -> (Day, Day) {
    let end = month_start(day + 1, 0);
    (month_start(end, -1), end)
}

/// adds up an account's balance on every day of a month. a day without one has the last before it.
/// days before the first one ever have that first one, as the best guess there is.
fn sum_of_days(db: &Db, id: &str, from: Day, to: Day) -> Result<i64, String> {
    let sql = "SELECT day, balance FROM balances WHERE account_id = ?1 AND day < ?3 AND day >=
        COALESCE((SELECT MAX(day) FROM balances WHERE account_id = ?1 AND day <= ?2), ?2)
        ORDER BY day";
    let mut known = db.rows(sql, &[id.into(), from.into(), to.into()])?;
    if known.is_empty() {
        let sql = "SELECT day, balance FROM balances WHERE account_id = ? ORDER BY day LIMIT 1";
        known = db.rows(sql, &[id.into()])?;
    }
    let mut sum = 0;
    for (at, row) in known.iter().enumerate() {
        let start = if at == 0 { from } else { row.int(0) };
        let end = known.get(at + 1).map_or(to, |next| next.int(0));
        sum += row.int(1) * (end - start);
    }
    Ok(sum)
}

/// true for a kind an account can have.
pub fn is_kind(kind: &str) -> bool {
    KINDS.iter().any(|(slug, ..)| *slug == kind)
}

/// the ids of the accounts entered by hand. loans share their bank, but aren't among them.
pub fn all(db: &Db) -> Result<Vec<String>, String> {
    let sql = "SELECT id FROM accounts WHERE item_id = ?
        AND id NOT IN (SELECT account_id FROM loans)";
    let rows = db.rows(sql, &[BANK.into()])?;
    Ok(rows.iter().map(|row| row.text(0)).collect())
}

/// adds an account, or changes one. an older day fills in the past and leaves a newer balance be.
pub fn save(db: &Db, held: &Held, today: Day) -> Result<(), String> {
    let (_, kind, subtype) = KINDS
        .iter()
        .find(|(slug, ..)| *slug == held.kind)
        .ok_or("an account entered by hand has an unknown kind")?;
    db.atomic(|| {
        let mut id = held.id.to_string();
        if id.is_empty() {
            let (day, balance) = held.balance.ok_or("a new account has no balance")?;
            add_bank(db)?;
            let sql = "INSERT INTO accounts (id, item_id, name, type)
                VALUES ('held-' || lower(hex(randomblob(8))), ?, ?, ?) RETURNING id";
            let rows = db.rows(sql, &[BANK.into(), held.name.into(), (*kind).into()])?;
            id = rows.first().ok_or("the new account wasn't saved")?.text(0);
            let sql = "INSERT INTO held (account_id, as_of, balance) VALUES (?, ?, ?)";
            db.run(sql, &[id.as_str().into(), day.into(), balance.into()])?;
        }
        if let Some((day, balance)) = held.balance {
            let values = [id.as_str().into(), day.into(), balance.into()];
            let sql = "INSERT INTO balances VALUES (?, ?, ?)
                ON CONFLICT(account_id, day) DO UPDATE SET balance = excluded.balance";
            db.run(sql, &values)?;
            let sql =
                "UPDATE held SET as_of = ?2, balance = ?3 WHERE account_id = ?1 AND as_of <= ?2";
            db.run(sql, &values)?;
        }
        let sql = "UPDATE accounts SET name = ?, type = ?, subtype = ? WHERE id = ?";
        let values = [
            held.name.into(),
            (*kind).into(),
            (*subtype).into(),
            id.as_str().into(),
        ];
        db.run(sql, &values)?;
        let old = "DELETE FROM held_monthly WHERE account_id = ?";
        db.run(old, &[id.as_str().into()])?;
        for (place, one) in (0_i64..).zip(&held.monthly) {
            let (amount, rate, of) = match &one.size {
                Size::Set(amount) => (*amount, None, None),
                Size::Yearly(rate) => (0, Some(*rate), None),
                Size::Of(account, rate) => (0, Some(*rate), Some(account.as_str())),
            };
            let values = [
                id.as_str().into(),
                place.into(),
                one.name.as_str().into(),
                amount.into(),
                one.day.into(),
                rate.into(),
                of.into(),
            ];
            let sql = "INSERT INTO held_monthly
                (account_id, place, name, amount, day, rate, of_account) VALUES (?, ?, ?, ?, ?, ?, ?)";
            db.run(sql, &values)?;
        }
        Ok(())
    })?;
    refresh(db, today)
}

/// what comes and goes each month, in the order it was entered.
pub fn monthly(db: &Db, id: &str) -> Result<Vec<Monthly>, String> {
    let sql = "SELECT name, amount, day, rate, of_account FROM held_monthly
        WHERE account_id = ? ORDER BY place";
    let rows = db.rows(sql, &[id.into()])?;
    let list = rows.iter().map(|row| Monthly {
        name: row.text(0),
        size: match (row.opt_int(3), row.opt_text(4)) {
            (None, _) => Size::Set(row.int(1)),
            (Some(rate), None) => Size::Yearly(rate),
            (Some(rate), Some(account)) => Size::Of(account, rate),
        },
        day: row.int(2),
    });
    Ok(list.collect())
}

/// the days something monthly happens after a balance was typed. one due that same day is taken to be in it
/// already. a short month uses its last day.
fn days_after(as_of: Day, on: i64, today: Day) -> Vec<Day> {
    (0..)
        .map(|month| {
            let next = month_start(as_of, month + 1);
            if on < 0 {
                next + on
            } else {
                (month_start(as_of, month) + on - 1).min(next - 1)
            }
        })
        .take_while(|day| *day <= today)
        .filter(|day| *day > as_of)
        .collect()
}

/// works out every balance again: the one typed last, plus what came and went since.
pub fn refresh(db: &Db, today: Day) -> Result<(), String> {
    db.atomic(|| {
        // the ones that go by another account come last, because that one may be here too
        let sql = "SELECT account_id, as_of, balance FROM held h ORDER BY EXISTS (SELECT 1
            FROM held_monthly m WHERE m.account_id = h.account_id AND of_account IS NOT NULL)";
        for row in db.rows(sql, &[])? {
            let (id, as_of, mut balance) = (row.text(0), row.int(1), row.int(2));
            // an amount or a day may have changed since these were worked out
            let sql = "DELETE FROM balances WHERE account_id = ? AND day > ?";
            db.run(sql, &[id.as_str().into(), as_of.into()])?;
            let monthly = monthly(db, &id)?;
            let mut due: BTreeMap<Day, Vec<&Monthly>> = BTreeMap::new();
            for one in &monthly {
                for day in days_after(as_of, one.day, today) {
                    due.entry(day).or_default().push(one);
                }
            }
            // one day at a time, because interest goes by the balances before it
            for (day, list) in due {
                let mut change = 0;
                for one in list {
                    change += one.amount(db, &id, day)?;
                }
                // fees can use up an account, but it can't owe anything
                balance = (balance + change).max(0);
                let sql = "INSERT INTO balances VALUES (?, ?, ?)";
                db.run(sql, &[id.as_str().into(), day.into(), balance.into()])?;
            }
            let sql = "UPDATE accounts SET balance = ? WHERE id = ?";
            db.run(sql, &[balance.into(), id.as_str().into()])?;
        }
        Ok(())
    })
}

/// forgets an account and its past balances. goals stop counting it.
pub fn remove(db: &Db, id: &str) -> Result<(), String> {
    db.run("DELETE FROM accounts WHERE id = ?", &[id.into()])
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use crate::date::{format, parse};
    use super::{days_after, month_behind, rounded};

    #[test]
    fn goes_by_the_month_that_ended() {
        for (day, from, to) in [
            ("2026-12-07", "2026-11-01", "2026-12-01"),
            ("2026-12-30", "2026-11-01", "2026-12-01"),
            ("2026-12-31", "2026-12-01", "2027-01-01"),
            ("2027-01-01", "2026-12-01", "2027-01-01"),
        ] {
            let (start, end) = month_behind(parse(day).expect("valid"));
            assert_eq!((format(start).as_str(), format(end).as_str()), (from, to));
        }
    }

    #[test]
    fn rounds_both_ways_alike() {
        assert_eq!([rounded(15, 10), rounded(-15, 10)], [2, -2]);
        assert_eq!([rounded(14, 10), rounded(-14, 10)], [1, -1]);
    }

    #[test]
    fn happens_once_a_month() {
        let on = |as_of: &str, day: i64, today: &str| -> Vec<String> {
            let [as_of, today] = [as_of, today].map(|text| parse(text).expect("valid"));
            days_after(as_of, day, today)
                .into_iter()
                .map(format)
                .collect()
        };
        // the day it was typed is already in the balance, and today counts
        assert_eq!(
            on("2026-11-15", 15, "2027-01-15"),
            ["2026-12-15", "2027-01-15"]
        );
        assert_eq!(on("2026-11-14", 15, "2026-11-15"), ["2026-11-15"]);
        assert!(on("2026-11-15", 15, "2026-12-14").is_empty());
        // months without that day use their last one
        assert_eq!(
            on("2027-01-31", 31, "2027-04-30"),
            ["2027-02-28", "2027-03-31", "2027-04-30"]
        );
        // counted from the end, whatever the length
        assert_eq!(
            on("2027-01-31", -1, "2027-03-31"),
            ["2027-02-28", "2027-03-31"]
        );
        assert_eq!(
            on("2027-01-29", -3, "2027-04-28"),
            ["2027-02-26", "2027-03-29", "2027-04-28"]
        );
    }
}
