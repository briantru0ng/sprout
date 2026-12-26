//! savings goals. a goal is a target and its part of one or more accounts: a set amount, or all
//! that's left once the set amounts are taken out. so one savings account can hold many goals.

use crate::worth::{Account, accounts, balances_on, first_day};
use crate::date::{Day, format};
use crate::json::{Json, obj};
use crate::sqlite::Db;

/// plenty for one household, and it bounds the work behind the dashboard
pub const MAX_GOALS: i64 = 20;
/// how far back the pace looks. long enough to smooth out one odd month
const PACE_DAYS: Day = 90;
/// less than four weeks can miss a payday, so there is no pace before that
const MIN_PACE_DAYS: Day = 28;
/// a date further off than this says "not at this pace" better than a year would
const FAR: Day = 50 * 365;
/// account types that are for saving, ticked for a new goal
const SAVINGS: [&str; 3] = ["savings", "money market", "cd"];

/// what a goal is made of, checked before it gets here.
pub struct Goal<'a> {
    pub name: &'a str,
    pub target: i64,
    pub by: Option<Day>,
    pub parts: &'a [Part],
}

/// what a goal has in one account.
pub struct Part {
    pub goal: i64,
    pub account: String,
    /// cents, or nothing for all that's left
    pub amount: Option<i64>,
}

/// true for an account meant for saving.
fn is_savings(account: &Account) -> bool {
    SAVINGS.contains(&account.subtype.to_lowercase().as_str())
}

/// accounts that can count toward a goal: anything you own, never a debt.
pub fn choices(db: &Db) -> Result<Vec<Account>, String> {
    let mut list = accounts(db)?;
    list.retain(|account| account.kind != "owed");
    // savings first, then other cash, because that is where most goals are kept
    list.sort_by_key(|account| (!is_savings(account), account.kind != "cash"));
    Ok(list)
}

/// every goal's part of every account.
pub fn parts(db: &Db) -> Result<Vec<Part>, String> {
    let rows = db.rows("SELECT goal_id, account_id, amount FROM goal_parts", &[])?;
    let list = rows.iter().map(|row| Part {
        goal: row.int(0),
        account: row.text(1),
        amount: row.opt_int(2),
    });
    Ok(list.collect())
}

/// the set amounts taken out of an account, leaving out one goal's own.
pub fn set_aside(parts: &[Part], account: &str, except: Option<i64>) -> i64 {
    let others = parts
        .iter()
        .filter(|part| part.account == account && Some(part.goal) != except);
    others.filter_map(|part| part.amount).sum()
}

/// the goal that has all that's left in an account.
pub fn rest_of(parts: &[Part], account: &str) -> Option<i64> {
    let mut rest = parts
        .iter()
        .filter(|part| part.account == account && part.amount.is_none());
    rest.next().map(|part| part.goal)
}

/// adds a goal, or replaces one. false when the one to replace is gone.
pub fn save(db: &Db, id: Option<i64>, goal: &Goal) -> Result<bool, String> {
    db.atomic(|| {
        let values = [goal.name.into(), goal.target.into(), goal.by.into()];
        let id = if let Some(id) = id {
            let [name, target, by] = values;
            let sql = "UPDATE goals SET name = ?, target = ?, by_day = ? WHERE id = ?";
            if db.run(sql, &[name, target, by, id.into()])? == 0 {
                return Ok(false);
            }
            db.run("DELETE FROM goal_parts WHERE goal_id = ?", &[id.into()])?;
            id
        } else {
            let sql = "INSERT INTO goals (name, target, by_day) VALUES (?, ?, ?) RETURNING id";
            let rows = db.rows(sql, &values)?;
            rows.first().ok_or("the new goal wasn't saved")?.int(0)
        };
        for part in goal.parts {
            let sql = "INSERT INTO goal_parts VALUES (?, ?, ?)";
            let account = part.account.as_str().into();
            db.run(sql, &[id.into(), account, part.amount.into()])?;
        }
        Ok(true)
    })
}

/// removes a goal. the accounts themselves are untouched.
pub fn remove(db: &Db, id: i64) -> Result<(), String> {
    db.run("DELETE FROM goals WHERE id = ?", &[id.into()])
        .map(|_| ())
}

/// how much these accounts have grown per 30 days lately, once there is enough history. set
/// amounts only change by hand, so only accounts where a goal has what's left are asked about.
fn pace(db: &Db, list: &[Account], today: Day) -> Result<Option<i64>, String> {
    let from = first_day(db, list, today)?.max(today - PACE_DAYS);
    let days = today - from;
    if list.is_empty() || days < MIN_PACE_DAYS {
        return Ok(None);
    }
    let now: i64 = list.iter().map(|account| account.balance).sum();
    let before: i64 = balances_on(db, list, from)?.iter().sum();
    Ok(Some((now - before) * 30 / days))
}

/// what has to go in every 30 days to be done in time, rounded up.
fn needed(left: i64, days: Day) -> i64 {
    // with less than a month to go, all of it is due now
    let days = days.max(30);
    (left * 30 + days - 1) / days
}

/// the day the rest is saved at this pace, if that is within sight.
fn arrival(left: i64, pace: Option<i64>, today: Day) -> Option<Day> {
    let pace = pace.filter(|pace| *pace > 0)?;
    let days = left * 30 / pace;
    (left > 0 && days <= FAR).then_some(today + days)
}

/// every goal with its progress, and the accounts to choose from.
pub fn goals(db: &Db, today: Day) -> Result<Json, String> {
    let (accounts, parts) = (choices(db)?, parts(db)?);
    let offered = accounts.iter().map(|account| {
        let aside = set_aside(&parts, &account.id, None);
        obj([
            ("id", account.id.as_str().into()),
            ("name", account.name.as_str().into()),
            ("mask", account.mask.as_str().into()),
            ("bank", account.bank.as_str().into()),
            ("balance", account.balance.into()),
            ("saves", is_savings(account).into()),
            // below zero when more is set aside than the account still holds
            ("left", (account.balance - aside).into()),
            ("rest", rest_of(&parts, &account.id).into()),
        ])
    });
    let offered: Vec<Json> = offered.collect();
    let mut list = Vec::new();
    for row in db.rows(
        "SELECT id, name, target, by_day FROM goals ORDER BY id",
        &[],
    )? {
        let (id, target, by) = (row.int(0), row.int(2), row.opt_int(3));
        let (mut saved, mut missing, mut held) = (0, 0, Vec::new());
        let mut growing = Vec::new();
        for part in parts.iter().filter(|part| part.goal == id) {
            // a disconnected bank's balance is old, so it is left out and said so
            let Some(account) = accounts.iter().find(|a| a.id == part.account) else {
                missing += 1;
                continue;
            };
            let holds = part
                .amount
                .unwrap_or_else(|| (account.balance - set_aside(&parts, &account.id, None)).max(0));
            if part.amount.is_none() {
                growing.push(account.clone());
            }
            saved += holds;
            held.push(obj([
                ("account", part.account.as_str().into()),
                ("amount", part.amount.into()),
                ("holds", holds.into()),
            ]));
        }
        let left = target - saved;
        let pace = pace(db, &growing, today)?;
        let due = by.filter(|by| left > 0 && *by > today);
        list.push(obj([
            ("id", id.into()),
            ("name", row.text(1).into()),
            ("target", target.into()),
            ("by", by.map(format).into()),
            (
                "is_late",
                (left > 0 && by.is_some_and(|by| by <= today)).into(),
            ),
            ("saved", saved.into()),
            ("grows", (!growing.is_empty()).into()),
            ("pace", pace.into()),
            ("needed", due.map(|by| needed(left, by - today)).into()),
            ("arrives", arrival(left, pace, today).map(format).into()),
            ("parts", held.into()),
            ("missing", missing.into()),
        ]));
    }
    Ok(obj([("goals", list.into()), ("accounts", offered.into())]))
}

#[cfg(test)]
mod tests {
    use super::{arrival, needed};

    #[test]
    fn works_out_what_is_needed() {
        assert_eq!(needed(120_000, 120), 30_000);
        // a cent short every month would miss the target
        assert_eq!(needed(100, 90), 34);
        assert_eq!(needed(50_000, 3), 50_000);
    }

    #[test]
    fn arrives_only_when_growing() {
        assert_eq!(arrival(60_000, Some(30_000), 100), Some(160));
        for pace in [None, Some(0), Some(-500), Some(1)] {
            assert_eq!(arrival(60_000, pace, 100), None);
        }
        assert_eq!(arrival(0, Some(100), 100), None);
    }
}
