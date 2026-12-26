//! loans entered by hand, for lenders plaid can't reach. a loan is kept as an ordinary account, so
//! net worth and its history count it like any other. its balance is worked out from the last one
//! you entered, less the payments seen since, plus interest.

use crate::date::{Day, format, unix_now};
use crate::store::match_transfers;
use crate::json::{Json, obj};
use std::collections::HashMap;
use crate::sqlite::Db;

/// plenty for one household, and it bounds the work after a sync
pub const MAX_LOANS: usize = 20;
/// the made-up bank that holds these accounts. it is never synced or listed as a connection
const BANK: &str = "manual";
/// how far back to look for payments to choose from. long enough for a yearly one
const PAYEE_DAYS: Day = 400;
/// the most payees to choose from, likely ones first
const PAYEES: i64 = 200;
/// a rate is in thousandths of a percent a year, so a day's interest on a cent is one part in this
const DAILY: i64 = 100_000 * 365;

/// a loan as entered, checked before it gets here.
pub struct Loan {
    /// empty for a new one
    pub id: String,
    pub name: String,
    pub balance: i64,
    pub as_of: Day,
    pub rate: i64,
    /// the account that pays it, and the merchant key its payments have there
    pub pays: Option<(String, String)>,
}

/// where a loan stands after some days.
#[derive(Debug, PartialEq)]
struct Standing {
    /// what is owed at the end of each day, from the day it was entered
    days: Vec<i64>,
    paid: i64,
    interest: i64,
}

/// follows a loan day by day. interest is simple, as on federal student loans, and a payment covers
/// the interest first. a payment that bounced comes back negative and is owed again.
fn follow(loan: &Loan, payments: &HashMap<Day, i64>, today: Day) -> Standing {
    let (mut principal, mut accrued) = (loan.balance, 0);
    let (mut paid, mut interest) = (0, 0);
    let mut days = vec![loan.balance];
    for day in loan.as_of + 1..=today {
        accrued += principal * loan.rate;
        interest += principal * loan.rate;
        let payment = payments.get(&day).copied().unwrap_or(0);
        paid += payment;
        let covered = payment.clamp(0, accrued / DAILY);
        accrued -= covered * DAILY;
        principal -= payment - covered;
        if principal <= 0 {
            // paid off. anything over that isn't money the lender owes you as far as we know
            (principal, accrued) = (0, 0);
        }
        days.push(principal + (accrued + DAILY / 2) / DAILY);
    }
    Standing {
        days,
        paid,
        interest: (interest + DAILY / 2) / DAILY,
    }
}

/// every loan, in the order they were added.
pub fn all(db: &Db) -> Result<Vec<Loan>, String> {
    let sql = "SELECT l.account_id, a.name, l.balance, l.as_of, l.rate, l.pays_from, l.payee
        FROM loans l JOIN accounts a ON a.id = l.account_id ORDER BY l.rowid";
    let list = db.rows(sql, &[])?.into_iter().map(|row| Loan {
        id: row.text(0),
        name: row.text(1),
        balance: row.int(2),
        as_of: row.int(3),
        rate: row.int(4),
        pays: row.opt_text(5).zip(row.opt_text(6)),
    });
    Ok(list.collect())
}

/// settled payments since the balance was entered, by day. one on that same day is taken to be
/// in the balance already.
fn payments(db: &Db, loan: &Loan) -> Result<HashMap<Day, i64>, String> {
    let Some((account, payee)) = &loan.pays else {
        return Ok(HashMap::new());
    };
    let sql = "SELECT posted, SUM(amount) FROM transactions WHERE merchant_key = ?
        AND account_id = ? AND posted > ? AND NOT pending AND currency = 'USD' GROUP BY posted";
    let values = [
        payee.as_str().into(),
        account.as_str().into(),
        loan.as_of.into(),
    ];
    let rows = db.rows(sql, &values)?;
    Ok(rows.iter().map(|row| (row.int(0), row.int(1))).collect())
}

/// works out every loan's balance again. the days since it was entered are rewritten too, because
/// a bank can report a payment late.
pub fn refresh(db: &Db, today: Day) -> Result<(), String> {
    db.atomic(|| {
        for loan in all(db)? {
            let standing = follow(&loan, &payments(db, &loan)?, today);
            for (day, balance) in (loan.as_of..).zip(&standing.days) {
                db.run(
                    "INSERT INTO balances VALUES (?, ?, ?)
                        ON CONFLICT(account_id, day) DO UPDATE SET balance = excluded.balance",
                    &[loan.id.as_str().into(), day.into(), (*balance).into()],
                )?;
            }
            let now = standing.days.last().copied();
            let sql = "UPDATE accounts SET balance = ? WHERE id = ?";
            db.run(sql, &[now.into(), loan.id.as_str().into()])?;
        }
        Ok(())
    })
}

/// adds a loan, or replaces one.
pub fn save(db: &Db, loan: &Loan, today: Day) -> Result<(), String> {
    db.atomic(|| {
        let mut id = loan.id.clone();
        if id.is_empty() {
            let bank = "INSERT INTO items (id, institution_id, name, token, status, created_at)
                VALUES (?1, ?1, 'Entered by you', '', 'manual', ?2) ON CONFLICT DO NOTHING";
            db.run(bank, &[BANK.into(), unix_now().into()])?;
            let account = "INSERT INTO accounts (id, item_id, name, type)
                VALUES ('loan-' || lower(hex(randomblob(8))), ?, ?, 'loan') RETURNING id";
            let rows = db.rows(account, &[BANK.into(), loan.name.as_str().into()])?;
            id = rows.first().ok_or("the new loan wasn't saved")?.text(0);
        } else {
            let sql = "UPDATE accounts SET name = ? WHERE id = ?";
            db.run(sql, &[loan.name.as_str().into(), id.as_str().into()])?;
        }
        let (from, payee) = loan.pays.clone().unzip();
        db.run(
            "INSERT INTO loans VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(account_id) DO UPDATE SET
                balance = excluded.balance, as_of = excluded.as_of, rate = excluded.rate,
                pays_from = excluded.pays_from, payee = excluded.payee",
            &[
                id.into(),
                loan.balance.into(),
                loan.as_of.into(),
                loan.rate.into(),
                from.into(),
                payee.into(),
            ],
        )?;
        // a payment that was taken for a transfer isn't one after all
        db.run(
            "DELETE FROM transfers WHERE status <> 'rejected' AND EXISTS (SELECT 1
                FROM transactions t JOIN loans l ON l.pays_from = t.account_id AND l.payee = t.merchant_key
                WHERE t.id IN (out_id, in_id))",
            &[],
        )?;
        match_transfers(db)
    })?;
    refresh(db, today)
}

/// forgets a loan and its past balances. its payments go back to how they were sorted before.
pub fn remove(db: &Db, id: &str) -> Result<(), String> {
    db.atomic(|| {
        // only one entered by hand, never a bank's own account
        let sql = "DELETE FROM accounts WHERE id = ? AND item_id = ?";
        db.run(sql, &[id.into(), BANK.into()])?;
        match_transfers(db)
    })
}

/// true when this account has paid this payee, so a loan can follow it.
pub fn has_paid(db: &Db, account: &str, payee: &str) -> Result<bool, String> {
    let sql = "SELECT 1 FROM transactions t JOIN accounts a ON a.id = t.account_id
        WHERE t.merchant_key = ? AND t.account_id = ? AND a.type = 'depository' LIMIT 1";
    Ok(!db.rows(sql, &[payee.into(), account.into()])?.is_empty())
}

/// every loan with how its balance came about.
pub fn loans(db: &Db, today: Day) -> Result<Json, String> {
    let mut list = Vec::new();
    for loan in all(db)? {
        let payments = payments(db, &loan)?;
        let standing = follow(&loan, &payments, today);
        let mut payer = None;
        if let Some((account, payee)) = &loan.pays {
            let sql = "SELECT a.name, a.mask, i.status = 'disconnected',
                    (SELECT merchant FROM transactions WHERE merchant_key = ? AND account_id = a.id
                        ORDER BY day DESC LIMIT 1)
                FROM accounts a JOIN items i ON i.id = a.item_id WHERE a.id = ?";
            let rows = db.rows(sql, &[payee.as_str().into(), account.as_str().into()])?;
            payer = rows.first().map(|row| {
                obj([
                    ("account", account.as_str().into()),
                    ("payee", payee.as_str().into()),
                    ("account_name", row.text(0).into()),
                    ("mask", row.text(1).into()),
                    ("closed", (row.int(2) == 1).into()),
                    ("name", row.opt_text(3).into()),
                ])
            });
        }
        list.push(obj([
            ("id", loan.id.as_str().into()),
            ("name", loan.name.as_str().into()),
            ("balance", standing.days.last().copied().into()),
            ("entered", loan.balance.into()),
            ("as_of", format(loan.as_of).into()),
            ("rate", loan.rate.into()),
            ("paid", standing.paid.into()),
            ("interest", standing.interest.into()),
            (
                "last_paid",
                payments.keys().max().copied().map(format).into(),
            ),
            ("pays", payer.into()),
        ]));
    }
    Ok(obj([("loans", list.into())]))
}

/// who your bank accounts have paid lately, to pick a loan's payments from.
pub fn payees(db: &Db, today: Day) -> Result<Json, String> {
    let sql =
        "SELECT t.account_id, a.name, a.mask, t.merchant_key, t.merchant, t.amount, MAX(t.day),
            MAX(t.plaid_category LIKE 'LOAN_PAYMENTS_%' OR t.merchant LIKE '%mohela%'
                OR t.merchant LIKE '%student%' OR t.merchant LIKE '%dept%ed%') AS likely
        FROM transactions t JOIN accounts a ON a.id = t.account_id JOIN items i ON i.id = a.item_id
        WHERE t.day >= ? AND t.amount > 0 AND a.type = 'depository' AND i.status <> 'disconnected'
            AND t.plaid_category <> 'LOAN_PAYMENTS_CREDIT_CARD_PAYMENT'
        GROUP BY t.account_id, t.merchant_key ORDER BY likely DESC, MAX(t.day) DESC LIMIT ?";
    let rows = db.rows(sql, &[(today - PAYEE_DAYS).into(), PAYEES.into()])?;
    let list = rows.iter().map(|row| {
        obj([
            ("account", row.text(0).into()),
            ("account_name", row.text(1).into()),
            ("mask", row.text(2).into()),
            ("payee", row.text(3).into()),
            ("name", row.text(4).into()),
            ("amount", row.int(5).into()),
            ("date", format(row.int(6)).into()),
        ])
    });
    Ok(obj([
        ("today", format(today).into()),
        ("payees", list.collect::<Vec<Json>>().into()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::{Loan, follow};
    use std::collections::HashMap;

    /// a loan entered on day 0.
    fn loan(balance: i64, rate: i64) -> Loan {
        Loan {
            id: String::new(),
            name: String::new(),
            balance,
            as_of: 0,
            rate,
            pays: None,
        }
    }

    #[test]
    fn interest_is_simple_and_paid_first() {
        // 5% of $36,500 is $5 a day
        let standing = follow(&loan(3_650_000, 5_000), &HashMap::from([(30, 40_000)]), 60);
        assert_eq!(standing.days[29], 3_650_000 + 29 * 500);
        // $150 of the payment is interest and $250 comes off what was borrowed
        assert_eq!(standing.days[30], 3_625_000);
        assert_eq!((standing.paid, standing.interest), (40_000, 29_897));
        assert_eq!(standing.days[60], 3_625_000 + 14_897);
    }

    #[test]
    fn stops_at_zero_and_undoes_a_bounced_payment() {
        let paid =
            |list: &[(i64, i64)]| follow(&loan(10_000, 0), &list.iter().copied().collect(), 5);
        assert_eq!(
            paid(&[(2, 4_000), (4, -4_000)]).days,
            [10_000, 10_000, 6_000, 6_000, 10_000, 10_000]
        );
        assert_eq!(paid(&[(1, 25_000)]).days.last(), Some(&0));
        assert_eq!(
            follow(&loan(10_000, 6_000), &HashMap::new(), 0).days,
            [10_000]
        );
    }
}
