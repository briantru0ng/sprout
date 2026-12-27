//! the database: its tables, and everything written during a sync.

use crate::categories::{INCOME, LOANS, MOVE, UNCATEGORIZED, from_plaid, is_income_sql, is_move_sql};
use crate::transfers::{Half, Payment, find, loan_payments};
use std::collections::HashSet;
use crate::date::{Day, parse};
use crate::sqlite::{Db, Val};
use crate::plaid::Changes;
use crate::crypto::Key;
use crate::json::Json;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS items (
    id TEXT PRIMARY KEY,
    institution_id TEXT NOT NULL,
    name TEXT NOT NULL,
    -- encrypted, empty once disconnected
    token TEXT NOT NULL,
    cursor TEXT NOT NULL DEFAULT '',
    -- ok, needs_login, error or disconnected. manual for the one that holds what you enter by hand
    status TEXT NOT NULL DEFAULT 'ok',
    error TEXT NOT NULL DEFAULT '',
    -- 1 once plaid has finished loading the old transactions
    complete INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    synced_at INTEGER
);
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    mask TEXT NOT NULL DEFAULT '',
    -- depository, credit, loan, investment or other
    type TEXT NOT NULL,
    subtype TEXT NOT NULL DEFAULT '',
    -- checking or savings when you chose it yourself, or null to go by the bank's
    own_subtype TEXT,
    balance INTEGER,
    currency TEXT NOT NULL DEFAULT 'USD'
);
CREATE TABLE IF NOT EXISTS transactions (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    -- cents, positive when money left the account
    amount INTEGER NOT NULL,
    currency TEXT NOT NULL,
    -- the day of the purchase, and the day the bank settled it
    day INTEGER NOT NULL,
    posted INTEGER NOT NULL,
    pending INTEGER NOT NULL,
    merchant TEXT NOT NULL,
    -- what a saved rule matches on
    merchant_key TEXT NOT NULL,
    plaid_category TEXT NOT NULL,
    auto_category TEXT NOT NULL,
    user_category TEXT,
    -- plaid's own confidence, from VERY_HIGH to LOW or UNKNOWN
    confidence TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS transactions_day ON transactions(day);
CREATE INDEX IF NOT EXISTS transactions_merchant ON transactions(merchant_key);
CREATE TABLE IF NOT EXISTS transfers (
    out_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    in_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    -- matched, suggested, rejected by you, or filed: undone because one half was filed as
    -- something else, for as long as it is
    status TEXT NOT NULL,
    PRIMARY KEY (out_id, in_id)
);
CREATE INDEX IF NOT EXISTS transfers_in ON transfers(in_id);
-- money that left a cash account and arrived on a connected loan. worked out again every time
CREATE TABLE IF NOT EXISTS loan_payments (
    id TEXT PRIMARY KEY REFERENCES transactions(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS rules (
    merchant_key TEXT PRIMARY KEY,
    category TEXT NOT NULL
);
-- the most you want to spend on a group or category each month, in cents
CREATE TABLE IF NOT EXISTS limits (
    category TEXT PRIMARY KEY,
    amount INTEGER NOT NULL
);
-- categories you added. the number is never reused, so an old one can't come back as another
CREATE TABLE IF NOT EXISTS own_categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- the group it belongs to
    parent TEXT NOT NULL,
    name TEXT NOT NULL
);
-- groups you added, beside the built-in ones. never reused either
CREATE TABLE IF NOT EXISTS own_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    -- 1 when what's filed there is money in, 0 when it's spending
    is_income INTEGER NOT NULL
);
-- the icon you chose for a group or category, and the colour of a group you added
CREATE TABLE IF NOT EXISTS looks (
    slug TEXT PRIMARY KEY,
    icon TEXT,
    color TEXT
);
CREATE TABLE IF NOT EXISTS goals (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    target INTEGER NOT NULL,
    -- the day to be done by, if there is one
    by_day INTEGER
);
-- what each goal has in an account: a set amount in cents, or null for all that's left
CREATE TABLE IF NOT EXISTS goal_parts (
    goal_id INTEGER NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    amount INTEGER,
    PRIMARY KEY (goal_id, account_id)
);
-- only one goal can have what's left, or the same dollar would count twice
CREATE UNIQUE INDEX IF NOT EXISTS goal_parts_rest ON goal_parts(account_id) WHERE amount IS NULL;
-- a loan entered by hand. its account holds the name and today's balance
CREATE TABLE IF NOT EXISTS loans (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    -- the day its balances were entered for
    as_of INTEGER NOT NULL,
    -- the account that pays it, and the merchant key of those payments
    pays_from TEXT REFERENCES accounts(id) ON DELETE SET NULL,
    payee TEXT
);
-- an account entered by hand, with the newest balance typed for it. `balances` has the rest
CREATE TABLE IF NOT EXISTS held (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    as_of INTEGER NOT NULL,
    balance INTEGER NOT NULL
);
-- what changes its balance every month: a contribution, interest or a fee
CREATE TABLE IF NOT EXISTS held_monthly (
    account_id TEXT NOT NULL REFERENCES held(account_id) ON DELETE CASCADE,
    place INTEGER NOT NULL,
    -- may be empty
    name TEXT NOT NULL,
    -- cents, negative when money leaves. 0 when there is a rate instead
    amount INTEGER NOT NULL,
    -- the day of the month, or negative to count from its end
    day INTEGER NOT NULL,
    -- thousandths of a percent: a year of its own balance, or a month of another account's
    rate INTEGER,
    of_account TEXT REFERENCES accounts(id) ON DELETE CASCADE,
    PRIMARY KEY (account_id, place)
);
-- the loans on one bill, each with its own rate
CREATE TABLE IF NOT EXISTS loan_parts (
    account_id TEXT NOT NULL REFERENCES loans(account_id) ON DELETE CASCADE,
    place INTEGER NOT NULL,
    name TEXT NOT NULL,
    -- cents owed on the day entered
    balance INTEGER NOT NULL,
    -- thousandths of a percent a year
    rate INTEGER NOT NULL,
    -- cents it gets of a usual payment, or null to go by what it owes
    due INTEGER,
    PRIMARY KEY (account_id, place)
);
-- a payment can go to only one bill
CREATE UNIQUE INDEX IF NOT EXISTS loans_payee ON loans(pays_from, payee);
CREATE TABLE IF NOT EXISTS balances (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    day INTEGER NOT NULL,
    balance INTEGER NOT NULL,
    PRIMARY KEY (account_id, day)
);
-- a saved way things could go. rates are thousandths of a percent, amounts cents a year
CREATE TABLE IF NOT EXISTS forecasts (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    growth INTEGER NOT NULL,
    cash_growth INTEGER NOT NULL,
    home_growth INTEGER NOT NULL,
    inflation INTEGER NOT NULL,
    loan_rate INTEGER NOT NULL,
    tax INTEGER NOT NULL,
    end_age INTEGER NOT NULL,
    paycheck INTEGER NOT NULL,
    -- null to follow the last twelve months
    income INTEGER,
    costs INTEGER,
    -- the cash to hold on to before investing the rest, or null to invest none
    keep INTEGER
);
-- what changes along the way, by calendar year
CREATE TABLE IF NOT EXISTS forecast_events (
    forecast_id INTEGER NOT NULL REFERENCES forecasts(id) ON DELETE CASCADE,
    place INTEGER NOT NULL,
    -- work, yearly, once or home
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    start INTEGER NOT NULL,
    until INTEGER,
    -- cents in today's money, negative when it goes out. the price of a home
    amount INTEGER NOT NULL,
    -- percent of income that stops
    share INTEGER NOT NULL,
    down INTEGER NOT NULL,
    rate INTEGER NOT NULL,
    years INTEGER NOT NULL,
    PRIMARY KEY (forecast_id, place)
);
-- accounts every forecast leaves out. a new account isn't here, so it counts
CREATE TABLE IF NOT EXISTS forecast_skips (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE
);
-- the local model's idea of a merchant. empty means it had none
CREATE TABLE IF NOT EXISTS guesses (
    merchant_key TEXT PRIMARY KEY,
    category TEXT NOT NULL,
    model TEXT NOT NULL
);
-- the local model's summary of a month, and the exact facts it was written from
CREATE TABLE IF NOT EXISTS recaps (
    month INTEGER PRIMARY KEY,
    facts TEXT NOT NULL,
    headline TEXT NOT NULL,
    picks TEXT NOT NULL,
    at INTEGER NOT NULL
);
-- one authenticator app per login. the secret is encrypted, or empty for the demo's fixed code
CREATE TABLE IF NOT EXISTS authenticators (
    login TEXT PRIMARY KEY,
    secret TEXT NOT NULL,
    -- the newest code used, so none works twice
    last_step INTEGER NOT NULL,
    -- wrong codes in a row, and when the next try is allowed
    failures INTEGER NOT NULL,
    locked_until INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    -- a hash of the token, so reading this table lets nobody in
    id TEXT PRIMARY KEY,
    login TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    used_at INTEGER NOT NULL,
    -- the tailscale login of the device it began on, the only one it works from
    device TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// the accounts meant for saving. cash only, because every row of an investment account counts
/// as moved, so its trades would look like money set aside.
const SAVERS: &str = "DROP VIEW IF EXISTS savers;
    CREATE VIEW savers AS SELECT id FROM accounts WHERE type = 'depository'
        AND LOWER(COALESCE(own_subtype, subtype)) IN ('savings', 'money market', 'cd');";

/// one place decides what each transaction counts as. every total reads this view,
/// so two screens can never disagree.
fn ledger_view() -> String {
    // a guess fills in only where plaid was lost or unsure, and never for transfers, income
    // or unexplained deposits, so it can move spending between groups but not change totals
    let guess = format!(
        "CASE WHEN g.category <> '' AND g.category <> t.auto_category
            AND t.auto_category NOT IN ('{MOVE}', '{INCOME}')
            AND (t.auto_category = '{UNCATEGORIZED}' OR t.confidence IN ('LOW', 'UNKNOWN'))
            AND (t.amount > 0 OR a.type = 'credit') THEN g.category END"
    );
    // many banks call a loan payment a transfer. once you say what it is, it counts as spending
    let loan = format!(
        "CASE WHEN l.account_id IS NOT NULL OR (p.id IS NOT NULL AND {}) THEN '{LOANS}' END",
        is_move_sql("t.auto_category")
    );
    let (is_move, is_income) = (is_move_sql("filed_as"), is_income_sql("filed_as"));
    let is_income_rule = is_income_sql("r.category");
    format!(
        "DROP VIEW IF EXISTS ledger;
        CREATE VIEW ledger AS
        SELECT *,
            -- a rule covers a merchant, but a match is about this one transfer, so it wins
            CASE WHEN matched AND NOT {is_move} THEN '{MOVE}' ELSE filed_as END AS category,
            CASE
            -- only cash and cards count. a loan account's own side would double the payment
            WHEN account_type NOT IN ('depository', 'credit') THEN 'move'
            WHEN currency <> 'USD' THEN 'unknown'
            WHEN matched OR {is_move} THEN 'move'
            WHEN {is_income} THEN 'income'
            -- unexplained money arriving isn't negative spending
            WHEN filed_as = '{UNCATEGORIZED}' AND amount < 0 AND account_type = 'depository'
                THEN 'unknown'
            ELSE 'spend' END AS kind
        FROM (
            SELECT t.id, t.account_id, t.amount, t.currency, t.day, t.posted, t.pending,
                t.merchant, t.merchant_key, t.plaid_category, t.user_category,
                COALESCE(t.user_category, r.category, {loan}, {guess}, t.auto_category) AS filed_as,
                t.user_category IS NULL AND r.category IS NULL AND {loan} IS NULL
                    AND {guess} IS NOT NULL AS guessed,
                COALESCE(l.account_id, p.id) AS loan,
                t.user_category IS NOT NULL OR r.category IS NOT NULL AS decided,
                a.name AS account, a.mask, a.type AS account_type,
                EXISTS (SELECT 1 FROM transfers x WHERE x.status = 'matched'
                    AND (x.out_id = t.id OR x.in_id = t.id)) AS matched
            FROM transactions t
            JOIN accounts a ON a.id = t.account_id
            -- buying from whoever pays you isn't negative income
            LEFT JOIN rules r ON r.merchant_key = t.merchant_key
                AND NOT ({is_income_rule} AND t.amount > 0)
            LEFT JOIN guesses g ON g.merchant_key = t.merchant_key
            LEFT JOIN loans l ON l.pays_from = t.account_id AND l.payee = t.merchant_key
            LEFT JOIN loan_payments p ON p.id = t.id
        );"
    )
}

/// opens the database and makes sure its tables exist.
pub fn open(path: &str, key: &Key) -> Result<Db, String> {
    let db = Db::open(path, key)?;
    db.exec("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    db.exec(SCHEMA)?;
    // databases from before the local model existed lack this column
    let has_confidence =
        "SELECT 1 FROM pragma_table_info('transactions') WHERE name = 'confidence'";
    if db.rows(has_confidence, &[])?.is_empty() {
        db.exec("ALTER TABLE transactions ADD COLUMN confidence TEXT NOT NULL DEFAULT ''")?;
    }
    // an account's type used to be only what the bank said
    let has_own = "SELECT 1 FROM pragma_table_info('accounts') WHERE name = 'own_subtype'";
    if db.rows(has_own, &[])?.is_empty() {
        db.exec("ALTER TABLE accounts ADD COLUMN own_subtype TEXT")?;
    }
    // a session used to belong to the device's own login. those end here, so people sign in again
    let has_device = "SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'device'";
    if db.rows(has_device, &[])?.is_empty() {
        db.exec("ALTER TABLE sessions ADD COLUMN device TEXT NOT NULL DEFAULT ''")?;
    }
    // goals used to take whole accounts, which is the same as having all that's left
    let whole = "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'goal_accounts'";
    if !db.rows(whole, &[])?.is_empty() {
        db.atomic(|| {
            db.exec(
                "INSERT OR IGNORE INTO goal_parts SELECT goal_id, account_id, NULL FROM goal_accounts;
                DROP TABLE goal_accounts;",
            )
        })?;
    }
    // the split of a payment used to be an estimate only
    let has_due = "SELECT 1 FROM pragma_table_info('loan_parts') WHERE name = 'due'";
    if db.rows(has_due, &[])?.is_empty() {
        db.exec("ALTER TABLE loan_parts ADD COLUMN due INTEGER")?;
    }
    // what changes an account each month used to be a set amount only
    let has_rate = "SELECT 1 FROM pragma_table_info('held_monthly') WHERE name = 'rate'";
    if db.rows(has_rate, &[])?.is_empty() {
        db.atomic(|| {
            db.exec(
                "ALTER TABLE held_monthly ADD COLUMN rate INTEGER;
                ALTER TABLE held_monthly ADD COLUMN of_account TEXT
                    REFERENCES accounts(id) ON DELETE CASCADE;",
            )
        })?;
    }
    // a loan used to be a single balance and rate
    let single = "SELECT 1 FROM pragma_table_info('loans') WHERE name = 'balance'";
    if !db.rows(single, &[])?.is_empty() {
        db.atomic(|| {
            db.exec(
                "INSERT OR IGNORE INTO loan_parts
                    SELECT account_id, 0, '', balance, rate, NULL FROM loans;
                ALTER TABLE loans DROP COLUMN balance;
                ALTER TABLE loans DROP COLUMN rate;",
            )
        })?;
    }
    // filing half of a match used to count as your no to the pair, so it never came back
    if meta(&db, "filed_pairs")?.is_none() {
        db.atomic(|| {
            let is_move = is_move_sql("COALESCE(t.user_category, r.category)");
            db.run(
                &format!(
                    "UPDATE transfers SET status = 'filed' WHERE status = 'rejected' AND EXISTS
                        (SELECT 1 FROM transactions t
                            LEFT JOIN rules r ON r.merchant_key = t.merchant_key
                            WHERE t.id IN (out_id, in_id) AND NOT {is_move})"
                ),
                &[],
            )?;
            set_meta(&db, "filed_pairs", "1")
        })?;
    }
    // in one step, because `sprout enroll` opens the database while the app is using it
    db.atomic(|| {
        db.exec(SAVERS)?;
        db.exec(&ledger_view())
    })?;
    Ok(db)
}

/// reads a small stored setting.
pub fn meta(db: &Db, key: &str) -> Result<Option<String>, String> {
    let rows = db.rows("SELECT value FROM meta WHERE key = ?", &[key.into()])?;
    Ok(rows.first().map(|row| row.text(0)))
}

/// writes a small stored setting.
pub fn set_meta(db: &Db, key: &str, value: &str) -> Result<(), String> {
    let sql =
        "INSERT INTO meta VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
    db.run(sql, &[key.into(), value.into()]).map(|_| ())
}

/// saves everything one sync brought back. all of it lands together with the new cursor,
/// so a crash halfway can't skip or repeat anything.
pub fn save_sync(
    db: &Db,
    item: &str,
    accounts: &[Json],
    changes: &Changes,
    today: Day,
    now: i64,
) -> Result<(), String> {
    db.atomic(|| {
        for account in accounts {
            save_account(db, item, account, today)?;
        }
        for transaction in &changes.upserts {
            save_transaction(db, transaction)?;
        }
        // last, because a transaction can be added and removed within one update
        for id in &changes.removed {
            db.run(
                "DELETE FROM transactions WHERE id = ?",
                &[id.as_str().into()],
            )?;
        }
        db.run(
            "UPDATE items SET cursor = ?, complete = MAX(complete, ?), synced_at = ?,
                status = 'ok', error = '' WHERE id = ?",
            &[
                changes.cursor.as_str().into(),
                changes.complete.into(),
                now.into(),
                item.into(),
            ],
        )?;
        match_transfers(db)
    })
}

/// sets what an account is for, or goes back to what the bank says. cash can be for checking or
/// savings, and an investment account can be any of the other three. one entered by hand already
/// has a kind. false when no account fits.
pub fn set_subtype(db: &Db, account: &str, subtype: Option<&str>) -> Result<bool, String> {
    let sql = "UPDATE accounts SET own_subtype = ?1 WHERE id = ?2 AND item_id <> 'manual' AND CASE
        WHEN type = 'depository' THEN ?1 IS NULL OR ?1 IN ('checking', 'savings')
        WHEN type IN ('investment', 'other') THEN ?1 IS NULL OR ?1 IN ('retirement', 'brokerage', 'hsa')
        ELSE 0 END";
    Ok(db.run(sql, &[subtype.into(), account.into()])? > 0)
}

/// saves an account and today's balance. a type you chose is kept.
fn save_account(db: &Db, item: &str, account: &Json, today: Day) -> Result<(), String> {
    let id = account
        .get("account_id")
        .str()
        .ok_or("account without an id")?;
    let balances = account.get("balances");
    let balance = balances.get("current").cents();
    let text = |key: &str| account.get(key).str().unwrap_or_default();
    let currency = balances.get("iso_currency_code").str().unwrap_or("USD");
    db.run(
        "INSERT INTO accounts (id, item_id, name, mask, type, subtype, balance, currency)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET
            name = excluded.name, mask = excluded.mask, balance = excluded.balance,
            type = excluded.type, subtype = excluded.subtype",
        &[
            id.into(),
            item.into(),
            text("name").into(),
            text("mask").into(),
            text("type").into(),
            text("subtype").into(),
            balance.into(),
            currency.into(),
        ],
    )?;
    if let Some(balance) = balance {
        db.run(
            "INSERT INTO balances VALUES (?, ?, ?)
                ON CONFLICT(account_id, day) DO UPDATE SET balance = excluded.balance",
            &[id.into(), today.into(), balance.into()],
        )?;
    }
    Ok(())
}

/// saves one transaction, keeping any category you chose for it.
fn save_transaction(db: &Db, transaction: &Json) -> Result<(), String> {
    let text = |key: &str| transaction.get(key).str().filter(|t| !t.trim().is_empty());
    let id = text("transaction_id").ok_or("transaction without an id")?;
    let amount = transaction
        .get("amount")
        .cents()
        .ok_or("transaction without an amount")?;
    let posted = text("date")
        .and_then(parse)
        .ok_or("transaction without a date")?;
    let day = text("authorized_date").and_then(parse).unwrap_or(posted);
    let merchant = text("merchant_name").or(text("name")).unwrap_or("Unknown");
    let key = text("merchant_entity_id").map_or_else(|| merchant.to_lowercase(), Into::into);
    let currency = text("iso_currency_code").or(text("unofficial_currency_code"));
    let sorted = transaction.get("personal_finance_category");
    let category = sorted.get("detailed").str().unwrap_or_default();
    let confidence = sorted.get("confidence_level").str().unwrap_or_default();

    // a pending purchase gets a new id when it settles. carry over what you picked
    let mut chosen = Val::Null;
    if let Some(pending) = text("pending_transaction_id") {
        let sql = "SELECT user_category FROM transactions WHERE id = ?";
        let rows = db.rows(sql, &[pending.into()])?;
        chosen = rows.first().and_then(|row| row.opt_text(0)).into();
        db.run("DELETE FROM transactions WHERE id = ?", &[pending.into()])?;
    }
    // a changed amount or account breaks an earlier match, so it gets checked again
    db.run(
        "DELETE FROM transfers WHERE (out_id = ?1 OR in_id = ?1) AND EXISTS
            (SELECT 1 FROM transactions WHERE id = ?1 AND amount <> ?2)",
        &[id.into(), amount.into()],
    )?;
    db.run(
        "INSERT INTO transactions VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET amount = excluded.amount, day = excluded.day,
            posted = excluded.posted, pending = excluded.pending, merchant = excluded.merchant,
            merchant_key = excluded.merchant_key, plaid_category = excluded.plaid_category,
            auto_category = excluded.auto_category, confidence = excluded.confidence",
        &[
            id.into(),
            text("account_id")
                .ok_or("transaction without an account")?
                .into(),
            amount.into(),
            currency.unwrap_or("USD").into(),
            day.into(),
            posted.into(),
            transaction.get("pending").is_true().into(),
            merchant.into(),
            key.into(),
            category.into(),
            from_plaid(category).into(),
            chosen,
            confidence.into(),
        ],
    )?;
    Ok(())
}

/// finds what paid each connected loan. many banks call that a transfer, and then it could pair
/// with the same amount arriving from someone else, hiding both the payment and the income.
fn find_loan_payments(db: &Db) -> Result<(), String> {
    db.run("DELETE FROM loan_payments", &[])?;
    let arrived =
        "SELECT t.posted, -t.amount FROM transactions t JOIN accounts a ON a.id = t.account_id
        WHERE a.type = 'loan' AND t.amount < 0 AND t.currency = 'USD' AND NOT t.pending";
    let arrived: Vec<(Day, i64)> = db
        .rows(arrived, &[])?
        .iter()
        .map(|row| (row.int(0), row.int(1)))
        .collect();
    if arrived.is_empty() {
        return Ok(());
    }
    let is_move = is_move_sql("filed_as");
    // your own word that it was a transfer stands, and so does a match with a card
    let left = format!(
        "SELECT id, posted, amount, NOT {is_move} FROM ledger l
        WHERE amount IN (SELECT -t.amount FROM transactions t JOIN accounts a ON a.id = t.account_id
                WHERE a.type = 'loan' AND t.amount < 0)
            AND account_type = 'depository' AND currency = 'USD' AND NOT pending
            AND ({is_move} AND NOT decided OR NOT {is_move}
                AND (decided OR plaid_category LIKE 'LOAN_PAYMENTS_%'))
            AND NOT EXISTS (SELECT 1 FROM transfers x JOIN transactions t ON t.id = x.in_id
                JOIN accounts a ON a.id = t.account_id
                WHERE x.out_id = l.id AND x.status = 'matched' AND a.type = 'credit')"
    );
    let left: Vec<Payment> = db
        .rows(&left, &[])?
        .iter()
        .map(|row| Payment {
            id: row.text(0),
            day: row.int(1),
            amount: row.int(2),
            spent: row.int(3) == 1,
        })
        .collect();
    for id in loan_payments(&arrived, &left) {
        db.run("INSERT INTO loan_payments VALUES (?)", &[id.into()])?;
    }
    // the loan's side can arrive after a wrong match was made
    db.run(
        "DELETE FROM transfers WHERE status = 'matched' AND out_id IN (SELECT id FROM loan_payments)",
        &[],
    )
    .map(|_| ())
}

/// looks for transfers among everything not already matched. suggestions are rebuilt each
/// time, while confirmed and rejected pairs are kept. one undone by filing is kept only while
/// a half is still filed as something else, so changing your mind brings the match back.
pub fn match_transfers(db: &Db) -> Result<(), String> {
    db.run("DELETE FROM transfers WHERE status = 'suggested'", &[])?;
    let still_filed = format!(
        "DELETE FROM transfers WHERE status = 'filed' AND NOT EXISTS (SELECT 1 FROM ledger
            WHERE id IN (out_id, in_id) AND decided AND NOT {})",
        is_move_sql("filed_as")
    );
    db.run(&still_filed, &[])?;
    find_loan_payments(db)?;
    let (hinted, kept) = (is_move_sql("category"), is_move_sql("user_category"));
    let halves: Vec<Half> = db
        .rows(
            &format!(
                "SELECT id, account_id, posted, amount, {hinted} FROM ledger
                WHERE NOT matched AND loan IS NULL AND NOT pending AND currency = 'USD' AND amount <> 0
                AND account_type IN ('depository', 'credit')
                -- if you filed it as spending yourself, that settles it
                AND (user_category IS NULL OR {kept})"
            ),
            &[],
        )?
        .iter()
        .map(|row| Half {
            id: row.text(0),
            account: row.text(1),
            day: row.int(2),
            amount: row.int(3),
            hinted: row.int(4) == 1,
        })
        .collect();
    let rejected: HashSet<(String, String)> = db
        .rows(
            "SELECT out_id, in_id FROM transfers WHERE status IN ('rejected', 'filed')",
            &[],
        )?
        .iter()
        .map(|row| (row.text(0), row.text(1)))
        .collect();
    for pair in find(&halves, &rejected) {
        let status = if pair.certain { "matched" } else { "suggested" };
        let values = [pair.out_id.into(), pair.in_id.into(), status.into()];
        db.run("INSERT INTO transfers VALUES (?, ?, ?)", &values)?;
    }
    Ok(())
}
