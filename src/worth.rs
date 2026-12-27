//! what every account adds up to, by kind of account and over time.

use crate::date::{Day, format};
use crate::json::{Json, obj};
use crate::http::Request;
use crate::report::banks;
use crate::sqlite::Db;

/// kinds of account, in the order the pages show them. owed is the only one that counts against you.
const KINDS: [(&str, &str); 6] = [
    ("cash", "Cash"),
    ("retire", "Retirement"),
    ("invest", "Investments"),
    ("health", "Health savings"),
    ("other", "Other"),
    ("owed", "Owed"),
];

/// words in a type or name that mark a retirement account
const RETIREMENT: [&str; 14] = [
    "retirement",
    "pension",
    "ira",
    "roth",
    "401a",
    "401k",
    "403b",
    "457b",
    "keogh",
    "sarsep",
    "tsp",
    "thrift",
    "deferred",
    "sharing",
];

/// the most points on the line, so a long history costs no more than a short one
const POINTS: i64 = 60;

/// one account that counts, with its latest balance in cents.
#[derive(Clone)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub mask: String,
    pub bank: String,
    pub subtype: String,
    pub balance: i64,
    pub kind: &'static str,
    /// true for an account meant for saving
    pub saves: bool,
    /// true for a loan, which is paid off over time, unlike a card
    pub is_loan: bool,
}

/// sorts an account by the type you chose, or else by what the bank says.
fn kind_with(own: Option<&str>, kind: &str, subtype: &str, name: &str) -> &'static str {
    match own {
        Some("hsa") => "health",
        Some("retirement") => "retire",
        Some("brokerage") => "invest",
        _ => kind_of(kind, subtype, name),
    }
}

/// sorts an account. some banks call a 457(b) a plain brokerage account, so its name counts too.
pub fn kind_of(kind: &str, subtype: &str, name: &str) -> &'static str {
    let text = format!("{subtype} {name}")
        .to_lowercase()
        .replace(['(', ')'], "");
    let mut words = text.split(|c: char| !c.is_alphanumeric());
    match kind {
        "credit" | "loan" => "owed",
        _ if subtype.eq_ignore_ascii_case("hsa") => "health",
        "depository" => "cash",
        _ if words.any(|word| RETIREMENT.contains(&word)) => "retire",
        "investment" => "invest",
        _ => "other",
    }
}

/// every account that counts toward net worth. the same ones as on the dashboard.
pub fn accounts(db: &Db) -> Result<Vec<Account>, String> {
    let sql = "SELECT a.id, a.name, a.mask, i.name, a.subtype, a.balance, a.type,
            COALESCE(a.own_subtype, a.subtype), a.id IN (SELECT id FROM savers), a.own_subtype
        FROM accounts a JOIN items i ON i.id = a.item_id
        WHERE i.status <> 'disconnected' AND a.currency = 'USD' AND a.balance IS NOT NULL
            AND a.type IN ('depository', 'credit', 'loan', 'investment', 'other')
        ORDER BY a.balance DESC, a.id";
    let list = db.rows(sql, &[])?.into_iter().map(|row| Account {
        id: row.text(0),
        name: row.text(1),
        mask: row.text(2),
        bank: row.text(3),
        kind: kind_with(
            row.opt_text(9).as_deref(),
            &row.text(6),
            &row.text(4),
            &row.text(1),
        ),
        subtype: row.text(7),
        saves: row.int(8) == 1,
        is_loan: row.text(6) == "loan",
        balance: row.int(5),
    });
    Ok(list.collect())
}

/// the first day every one of these accounts has a balance. before it, a missing account
/// would look like a sudden gain.
pub fn first_day(db: &Db, accounts: &[Account], today: Day) -> Result<Day, String> {
    let mut first = None;
    for account in accounts {
        let sql = "SELECT MIN(day) FROM balances WHERE account_id = ?";
        let rows = db.rows(sql, &[account.id.as_str().into()])?;
        first = first.max(rows.first().and_then(|row| row.opt_int(0)));
    }
    Ok(first.unwrap_or(today).min(today))
}

/// each account's balance at the end of a day, or its last one before that.
pub fn balances_on(db: &Db, accounts: &[Account], day: Day) -> Result<Vec<i64>, String> {
    let sql = "SELECT balance FROM balances WHERE account_id = ? AND day <= ?
        ORDER BY day DESC LIMIT 1";
    let of = |account: &Account| {
        let rows = db.rows(sql, &[account.id.as_str().into(), day.into()])?;
        Ok(rows.first().map_or(0, |row| row.int(0)))
    };
    accounts.iter().map(of).collect()
}

/// adds up balances. with everything together, what is owed counts against the rest.
fn total(accounts: &[Account], balances: &[i64], is_net: bool) -> i64 {
    let signed = accounts.iter().zip(balances).map(|(account, balance)| {
        if is_net && account.kind == "owed" {
            -balance
        } else {
            *balance
        }
    });
    signed.sum()
}

/// everything on the net worth page: all accounts, or only one kind of them.
pub fn worth(db: &Db, request: &Request, today: Day) -> Result<Json, String> {
    let mut accounts = accounts(db)?;
    let kinds: Vec<Json> = KINDS
        .iter()
        .filter(|(slug, _)| accounts.iter().any(|account| account.kind == *slug))
        .map(|(slug, name)| {
            let inside = accounts.iter().filter(|account| account.kind == *slug);
            let sum: i64 = inside.map(|account| account.balance).sum();
            obj([
                ("slug", (*slug).into()),
                ("name", (*name).into()),
                ("total", sum.into()),
            ])
        })
        .collect();
    // a kind with nothing in it, like after a bank is disconnected, falls back to everything
    let view = request
        .param("view")
        .filter(|view| accounts.iter().any(|account| account.kind == *view));
    if let Some(view) = view {
        accounts.retain(|account| account.kind == view);
    }
    let is_net = view.is_none();

    let oldest = match request.param("range") {
        Some("3m") => today - 91,
        Some("all") => Day::MIN,
        _ => today - 365,
    };
    let from = first_day(db, &accounts, today)?.max(oldest);
    let steps = (today - from).clamp(1, POINTS);
    let mut days = Vec::new();
    for step in 0..=steps {
        let day = from + (today - from) * step / steps;
        let balances = balances_on(db, &accounts, day)?;
        days.push(obj([
            ("date", format(day).into()),
            ("total", total(&accounts, &balances, is_net).into()),
        ]));
        if from == today {
            break;
        }
    }
    let before = balances_on(db, &accounts, from)?;
    let now: Vec<i64> = accounts.iter().map(|account| account.balance).collect();
    let list = accounts.iter().zip(&before).map(|(account, before)| {
        obj([
            ("id", account.id.as_str().into()),
            ("name", account.name.as_str().into()),
            ("mask", account.mask.as_str().into()),
            ("bank", account.bank.as_str().into()),
            ("subtype", account.subtype.as_str().into()),
            ("kind", account.kind.into()),
            ("balance", account.balance.into()),
            ("before", (*before).into()),
        ])
    });
    Ok(obj([
        ("banks", banks(db)?),
        ("view", view.into()),
        ("total", total(&accounts, &now, is_net).into()),
        ("kinds", kinds.into()),
        ("accounts", list.collect::<Vec<Json>>().into()),
        ("days", days.into()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::{kind_of, kind_with};

    #[test]
    fn your_choice_beats_the_bank_and_the_name() {
        let name = "UNIV RETIREMENT HEALTHCARE SAVINGS PL";
        let sort = |own| kind_with(own, "investment", "brokerage", name);
        assert_eq!(sort(None), "retire");
        assert_eq!(sort(Some("hsa")), "health");
        assert_eq!(sort(Some("brokerage")), "invest");
        assert_eq!(kind_with(Some("retirement"), "other", "", "X"), "retire");
        assert_eq!(kind_with(Some("savings"), "depository", "", "X"), "cash");
    }

    #[test]
    fn sorts_accounts_by_type_then_name() {
        for (kind, subtype, name, expected) in [
            ("depository", "checking", "Checking", "cash"),
            ("depository", "savings", "Retirement someday", "cash"),
            ("credit", "credit card", "Visa", "owed"),
            ("loan", "student", "Loan", "owed"),
            ("investment", "brokerage", "Main", "invest"),
            ("investment", "brokerage", "Admiral Shares", "invest"),
            ("investment", "hsa", "HSA", "health"),
            ("depository", "hsa", "HSA", "health"),
            ("investment", "roth", "Roth", "retire"),
            ("investment", "403B", "Work plan", "retire"),
            ("investment", "roth 401k", "Work plan", "retire"),
            // the bank's own label is wrong for these
            (
                "investment",
                "brokerage",
                "UNIVERSITY 457(B) PLAN",
                "retire",
            ),
            ("investment", "brokerage", "RETIREMENT HEALTHCARE", "retire"),
            ("other", "", "Something", "other"),
        ] {
            assert_eq!(kind_of(kind, subtype, name), expected, "{name}");
        }
    }
}
