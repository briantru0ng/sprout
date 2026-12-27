//! loans entered by hand, for lenders plaid can't reach. a loan is kept as an ordinary account, so
//! net worth and its history count it like any other. its balance is worked out from the last one
//! you entered, less the payments seen since, plus interest.

use crate::date::{Day, format, unix_now};
use crate::store::match_transfers;
use crate::json::{Json, obj};
use std::collections::HashMap;
use crate::sqlite::Db;

/// plenty for one household, and it bounds the work after a sync. each can hold as many parts
pub const MAX_LOANS: usize = 20;
/// the made-up bank that holds these accounts. it is never synced or listed as a connection
pub const BANK: &str = "manual";
/// how far back to look for payments to choose from. long enough for a yearly one
const PAYEE_DAYS: Day = 400;
/// the most payees to choose from, likely ones first
const PAYEES: i64 = 200;
/// how many payments to show the split of, newest first
const SPLITS: usize = 12;
/// a rate is in thousandths of a percent a year, so a day's interest on a cent is one part in this
const DAILY: i64 = 100_000 * 365;

/// what is owed to one lender, checked before it gets here. one bill can cover several loans.
pub struct Loan {
    /// empty for a new one
    pub id: String,
    pub name: String,
    pub as_of: Day,
    pub parts: Vec<Part>,
    /// the account that pays it, and the merchant key its payments have there
    pub pays: Option<(String, String)>,
}

/// one loan on the bill, as it was on the day it was entered.
#[derive(Clone)]
pub struct Part {
    /// may be empty
    pub name: String,
    pub balance: i64,
    pub rate: i64,
    /// what it gets of a usual payment, when you know better than our estimate
    pub due: Option<i64>,
}

/// where a bill stands after some days.
#[derive(Debug, PartialEq)]
struct Standing {
    /// everything owed at the end of each day, from the day it was entered
    days: Vec<i64>,
    /// what each loan has left now. they add up to the last day
    parts: Vec<i64>,
    /// how each payment was split, oldest first
    splits: Vec<Split>,
    paid: i64,
    interest: i64,
}

/// one payment, and what each loan got of it.
#[derive(Debug, PartialEq)]
struct Split {
    day: Day,
    amount: i64,
    /// each loan's share, and how much of that was interest
    shares: Vec<(i64, i64)>,
}

impl Split {
    /// as the page reads it. one from before the balances were entered is only an example.
    fn json(&self, is_counted: bool) -> Json {
        let shares = self.shares.iter().map(|(share, interest)| {
            obj([("share", (*share).into()), ("interest", (*interest).into())])
        });
        obj([
            ("date", format(self.day).into()),
            ("amount", self.amount.into()),
            ("shares", shares.collect::<Vec<Json>>().into()),
            ("counted", is_counted.into()),
        ])
    }
}

/// one loan while it is followed.
struct Running {
    principal: i64,
    /// unpaid interest, in parts of a cent
    accrued: i64,
    rate: i64,
    due: i64,
}

impl Running {
    /// what is owed, to the nearest cent.
    fn owed(&self) -> i64 {
        self.principal + (self.accrued + DAILY / 2) / DAILY
    }

    /// takes a payment, interest first, and returns how much was interest. one that bounced is
    /// negative, and is owed again.
    fn pay(&mut self, payment: i64) -> i64 {
        let covered = payment.clamp(0, self.accrued / DAILY);
        self.accrued -= covered * DAILY;
        self.principal -= payment - covered;
        if self.principal <= 0 {
            // paid off. anything over that isn't money the lender owes you as far as we know
            (self.principal, self.accrued) = (0, 0);
        }
        covered
    }
}

/// divides cents by weight. each takes its part of what remains, so rounding never loses a cent.
fn divide(amount: i64, weights: &[i64]) -> Vec<i64> {
    let (mut left, mut unmet) = (amount, weights.iter().sum::<i64>());
    let part = |weight: &i64| {
        // with nothing to go by, like a payment that bounced after everything was paid off, the
        // first takes it all
        let part = if unmet > 0 {
            (i128::from(left) * i128::from(*weight) / i128::from(unmet)) as i64
        } else {
            left
        };
        left -= part;
        unmet -= weight;
        part
    };
    weights.iter().map(part).collect()
}

/// splits a payment between the loans the way you said the lender does, or else by what each still
/// owes. the bank only knows the whole amount.
fn share(payment: i64, loans: &[Running]) -> Vec<i64> {
    let owed: Vec<i64> = loans.iter().map(Running::owed).collect();
    if payment >= owed.iter().sum() {
        return owed;
    }
    let due: Vec<i64> = loans.iter().map(|one| one.due).collect();
    let is_known = due.iter().any(|due| *due > 0);
    let mut shares = divide(payment, if is_known { &due } else { &owed });
    if payment > 0 {
        // a loan that is nearly done can't take its usual share, so the others get the rest
        let mut spare = 0;
        for (share, owed) in shares.iter_mut().zip(&owed) {
            spare += (*share - owed).max(0);
            *share = (*share).min(*owed);
        }
        let room: Vec<i64> = owed
            .iter()
            .zip(&shares)
            .map(|(owed, share)| owed - share)
            .collect();
        for (share, extra) in shares.iter_mut().zip(divide(spare, &room)) {
            *share += extra;
        }
    }
    shares
}

/// the loans as they were entered.
fn start(loan: &Loan) -> Vec<Running> {
    let loans = loan.parts.iter().map(|part| Running {
        principal: part.balance,
        accrued: 0,
        rate: part.rate,
        due: part.due.unwrap_or(0),
    });
    loans.collect()
}

/// follows a bill day by day. interest is simple, as on federal student loans.
fn follow(loan: &Loan, payments: &HashMap<Day, i64>, today: Day) -> Standing {
    let mut loans = start(loan);
    let owed = |loans: &[Running]| loans.iter().map(Running::owed).sum();
    let (mut paid, mut interest) = (0, 0);
    let mut days = vec![owed(&loans)];
    let mut splits = Vec::new();
    for day in loan.as_of + 1..=today {
        for one in &mut loans {
            one.accrued += one.principal * one.rate;
            interest += one.principal * one.rate;
        }
        if let Some(payment) = payments.get(&day) {
            paid += payment;
            let shares = share(*payment, &loans);
            let split = loans.iter_mut().zip(shares);
            let split = split.map(|(one, share)| (share, one.pay(share))).collect();
            // one that bounced isn't a payment
            if *payment > 0 {
                splits.push(Split {
                    day,
                    amount: *payment,
                    shares: split,
                });
            }
        }
        days.push(owed(&loans));
    }
    Standing {
        days,
        parts: loans.iter().map(Running::owed).collect(),
        splits,
        paid,
        interest: (interest + DAILY / 2) / DAILY,
    }
}

/// every bill, in the order they were added.
pub fn all(db: &Db) -> Result<Vec<Loan>, String> {
    let sql = "SELECT l.account_id, a.name, l.as_of, l.pays_from, l.payee
        FROM loans l JOIN accounts a ON a.id = l.account_id ORDER BY l.rowid";
    let mut list = Vec::new();
    for row in db.rows(sql, &[])? {
        let sql =
            "SELECT name, balance, rate, due FROM loan_parts WHERE account_id = ? ORDER BY place";
        let parts = db.rows(sql, &[row.text(0).into()])?;
        list.push(Loan {
            id: row.text(0),
            name: row.text(1),
            as_of: row.int(2),
            parts: parts
                .iter()
                .map(|part| Part {
                    name: part.text(0),
                    balance: part.int(1),
                    rate: part.int(2),
                    due: part.opt_int(3),
                })
                .collect(),
            pays: row.opt_text(3).zip(row.opt_text(4)),
        });
    }
    Ok(list)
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

/// how the newest payment up to the day of the balances would be split. it's already in them, so
/// it changes nothing, but it shows what to expect of the next one.
fn example(db: &Db, loan: &Loan) -> Result<Option<Split>, String> {
    let Some((account, payee)) = &loan.pays else {
        return Ok(None);
    };
    let sql = "SELECT posted, amount FROM transactions WHERE merchant_key = ? AND account_id = ?
        AND posted <= ? AND amount > 0 AND NOT pending AND currency = 'USD'
        ORDER BY posted DESC LIMIT 1";
    let values = [
        payee.as_str().into(),
        account.as_str().into(),
        loan.as_of.into(),
    ];
    let rows = db.rows(sql, &values)?;
    Ok(rows.first().map(|row| Split {
        day: row.int(0),
        amount: row.int(1),
        shares: share(row.int(1), &start(loan))
            .into_iter()
            .map(|share| (share, 0))
            .collect(),
    }))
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

/// makes sure the made-up bank is there.
pub fn add_bank(db: &Db) -> Result<(), String> {
    let sql = "INSERT INTO items (id, institution_id, name, token, status, created_at)
        VALUES (?1, ?1, 'Entered by you', '', 'manual', ?2) ON CONFLICT DO NOTHING";
    db.run(sql, &[BANK.into(), unix_now().into()]).map(|_| ())
}

/// adds a loan, or replaces one.
pub fn save(db: &Db, loan: &Loan, today: Day) -> Result<(), String> {
    db.atomic(|| {
        let mut id = loan.id.clone();
        if id.is_empty() {
            add_bank(db)?;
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
            "INSERT INTO loans VALUES (?, ?, ?, ?) ON CONFLICT(account_id) DO UPDATE SET
                as_of = excluded.as_of, pays_from = excluded.pays_from, payee = excluded.payee",
            &[
                id.as_str().into(),
                loan.as_of.into(),
                from.into(),
                payee.into(),
            ],
        )?;
        let old = "DELETE FROM loan_parts WHERE account_id = ?";
        db.run(old, &[id.as_str().into()])?;
        for (place, part) in (0_i64..).zip(&loan.parts) {
            db.run(
                "INSERT INTO loan_parts VALUES (?, ?, ?, ?, ?, ?)",
                &[
                    id.as_str().into(),
                    place.into(),
                    part.name.as_str().into(),
                    part.balance.into(),
                    part.rate.into(),
                    part.due.into(),
                ],
            )?;
        }
        // a payment that was taken for a transfer isn't one after all
        db.run(
            "DELETE FROM transfers WHERE status NOT IN ('rejected', 'filed') AND EXISTS (SELECT 1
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
        // only a loan entered by hand, never a bank's own account or another you added
        let sql = "DELETE FROM accounts WHERE id = ? AND id IN (SELECT account_id FROM loans)";
        db.run(sql, &[id.into()])?;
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
        let newest = standing.splits.iter().rev().take(SPLITS);
        let mut splits: Vec<Json> = newest.map(|split| split.json(true)).collect();
        if splits.is_empty() {
            splits.extend(example(db, &loan)?.map(|split| split.json(false)));
        }
        let parts = loan.parts.iter().zip(&standing.parts).map(|(part, now)| {
            obj([
                ("name", part.name.as_str().into()),
                ("entered", part.balance.into()),
                ("balance", (*now).into()),
                ("rate", part.rate.into()),
                ("due", part.due.into()),
            ])
        });
        list.push(obj([
            ("id", loan.id.as_str().into()),
            ("name", loan.name.as_str().into()),
            ("balance", standing.days.last().copied().into()),
            ("entered", standing.days.first().copied().into()),
            ("as_of", format(loan.as_of).into()),
            ("parts", parts.collect::<Vec<Json>>().into()),
            ("paid", standing.paid.into()),
            ("interest", standing.interest.into()),
            ("splits", splits.into()),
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
    use super::{Loan, Part, Running, Standing, follow, share};

    /// follows loans of (balance, rate) entered on day 0, with payments of (day, cents).
    fn after(loans: &[(i64, i64)], payments: &[(i64, i64)], days: i64) -> Standing {
        let part = |(balance, rate): &(i64, i64)| Part {
            name: String::new(),
            balance: *balance,
            rate: *rate,
            due: None,
        };
        let loan = Loan {
            id: String::new(),
            name: String::new(),
            as_of: 0,
            parts: loans.iter().map(part).collect(),
            pays: None,
        };
        follow(&loan, &payments.iter().copied().collect(), days)
    }

    #[test]
    fn interest_is_simple_and_paid_first() {
        // 5% of $36,500 is $5 a day
        let standing = after(&[(3_650_000, 5_000)], &[(30, 40_000)], 60);
        assert_eq!(standing.days[29], 3_650_000 + 29 * 500);
        // $150 of the payment is interest and $250 comes off what was borrowed
        assert_eq!(standing.days[30], 3_625_000);
        assert_eq!(standing.splits[0].shares, [(40_000, 15_000)]);
        assert_eq!((standing.paid, standing.interest), (40_000, 29_897));
        assert_eq!(standing.days[60], 3_625_000 + 14_897);
    }

    #[test]
    fn stops_at_zero_and_undoes_a_bounced_payment() {
        let days = |payments| after(&[(10_000, 0)], payments, 5).days;
        assert_eq!(
            days(&[(2, 4_000), (4, -4_000)]),
            [10_000, 10_000, 6_000, 6_000, 10_000, 10_000]
        );
        assert_eq!(days(&[(1, 25_000)]).last(), Some(&0));
        assert_eq!(days(&[(1, 10_000), (2, -10_000)]).last(), Some(&10_000));
        assert_eq!(after(&[(10_000, 6_000)], &[], 0).days, [10_000]);
    }

    #[test]
    fn your_own_split_wins() {
        let split = |payment, loans: &[(i64, i64)]| {
            let loans: Vec<Running> = loans
                .iter()
                .map(|(principal, due)| Running {
                    principal: *principal,
                    accrued: 0,
                    rate: 0,
                    due: *due,
                })
                .collect();
            share(payment, &loans)
        };
        assert_eq!(split(100, &[(5_000, 70), (9_000, 30)]), [70, 30]);
        // a bigger payment, or one that bounced, keeps the same proportions
        assert_eq!(split(200, &[(5_000, 70), (9_000, 30)]), [140, 60]);
        assert_eq!(split(-100, &[(5_000, 70), (9_000, 30)]), [-70, -30]);
        // the first has only 20 left, and the last was said to get nothing until then
        assert_eq!(split(100, &[(20, 70), (9_000, 30), (0, 0)]), [20, 80, 0]);
        assert_eq!(split(100, &[(20, 100), (900, 0)]), [20, 80]);
    }

    #[test]
    fn one_payment_covers_every_loan() {
        let even = after(&[(300_000, 0), (100_000, 0)], &[(1, 40_000)], 1);
        assert_eq!(even.parts, [270_000, 90_000]);
        assert_eq!(even.splits[0].shares, [(30_000, 0), (10_000, 0)]);
        // no cent is lost to rounding, and a loan that is paid off takes nothing more
        let odd = after(&[(100, 0), (100, 0), (100, 0), (0, 0)], &[(1, 100)], 1);
        assert_eq!((odd.parts.iter().sum::<i64>(), odd.parts[3]), (200, 0));
        let bounced = after(&[(100, 0), (50, 0)], &[(1, 150), (2, -90)], 2);
        assert_eq!(bounced.days, [150, 0, 90]);
        // the bounce itself isn't listed as a payment
        assert_eq!(bounced.splits.len(), 1);
        assert_eq!(bounced.splits[0].shares, [(100, 0), (50, 0)]);
        // each loan grows at its own rate, and together they are the total
        let mixed = after(&[(3_650_000, 5_000), (3_650_000, 0)], &[], 10);
        assert_eq!(mixed.parts, [3_655_000, 3_650_000]);
        assert_eq!(mixed.days[10], 7_305_000);
    }
}
