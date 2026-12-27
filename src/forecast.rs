//! where net worth could go from here, for one or more plans you save. arithmetic on what the
//! accounts and the ledger already say, worked out when asked and never stored.

use crate::date::{Day, format, from_ymd, month_start, to_ymd};
use crate::report::{banks, unsorted_in};
use crate::worth::{Account, accounts};
use crate::store::{meta, set_meta};
use std::collections::HashSet;
use crate::facts::oldest_day;
use crate::json::{Json, obj};
use crate::sqlite::Db;
use crate::loans;

/// enough to compare, and it bounds the work behind one page
pub const MAX_PLANS: usize = 4;
pub const MAX_EVENTS: usize = 20;
/// the furthest a plan looks, in years
pub const MAX_YEARS: i64 = 80;
/// how far to look before a birth year is known
const USUAL_YEARS: i64 = 30;
/// how many full months the starting figures come from
const MONTHS: i64 = 12;
/// history starting this many days into a month still counts as all of it
const SLACK: Day = 6;
/// how far the lower and higher lines stray from the chosen growth, in thousandths of a percent
const SPREAD: i64 = 2_000;
/// 100%, in thousandths of a percent
const WHOLE: i128 = 100_000;
/// what a price level of one is stored as
const LEVEL: i128 = 1_000_000_000_000;
/// what growth already covers, so counting it as income too would double it
const RETURNS: &str = "('INCOME_INTEREST_EARNED', 'INCOME_DIVIDENDS')";

/// the kinds of account money can be taken from, in the order they are used up
const POTS: [&str; 5] = ["cash", "invest", "other", "retire", "health"];
const CASH: usize = 0;
const INVEST: usize = 1;
const RETIRE: usize = 3;

/// one saved way things could go. rates are thousandths of a percent, amounts are cents a year.
#[derive(Clone)]
pub struct Plan {
    /// nothing until it is saved
    pub id: Option<i64>,
    pub name: String,
    /// for investments, retirement and health savings
    pub growth: i64,
    /// for cash and anything else
    pub cash_growth: i64,
    pub home_growth: i64,
    pub inflation: i64,
    /// for loans a bank reports, because it doesn't say
    pub loan_rate: i64,
    /// taken from what leaves a retirement account
    pub tax: i64,
    pub end_age: i64,
    /// what goes from pay to retirement without passing through a bank account
    pub paycheck: i64,
    /// your own figures, or nothing to follow the ledger
    pub income: Option<i64>,
    pub costs: Option<i64>,
    /// cash above this is invested. nothing leaves it all in cash
    pub keep: Option<i64>,
    pub events: Vec<Event>,
}

/// something that changes the plan from a year on.
#[derive(Clone)]
pub struct Event {
    pub name: String,
    pub start: i64,
    pub change: Change,
}

/// what an event does. amounts are in today's money, and positive when it comes in.
#[derive(Clone)]
pub enum Change {
    /// this percent of income stops, for good or until the end of a year
    Work {
        share: i64,
        until: Option<i64>,
    },
    Yearly {
        amount: i64,
        until: Option<i64>,
    },
    Once {
        amount: i64,
    },
    Home {
        price: i64,
        down: i64,
        rate: i64,
        years: i64,
    },
}

impl Default for Plan {
    fn default() -> Plan {
        Plan {
            id: None,
            name: "As things are".to_string(),
            growth: 7_000,
            cash_growth: 3_000,
            home_growth: 3_000,
            inflation: 3_000,
            loan_rate: 6_000,
            tax: 15_000,
            end_age: 90,
            paycheck: 0,
            income: None,
            costs: None,
            keep: None,
            events: Vec::new(),
        }
    }
}

/// a loan being paid off.
#[derive(Clone)]
struct Debt {
    owed: i128,
    rate: i64,
    /// cents a month, the same until it ends
    payment: i128,
}

/// what a plan starts from.
#[derive(Clone, Default)]
struct Start {
    pots: [i128; 5],
    debts: Vec<Debt>,
    /// cents a year
    income: i64,
    costs: i64,
}

/// the end of one year, in today's money.
#[derive(Default)]
struct Year {
    year: i64,
    pots: [i64; 5],
    home: i64,
    owed: i64,
    came: i64,
    went: i64,
}

impl Year {
    fn total(&self) -> i64 {
        self.pots.iter().sum::<i64>() + self.home - self.owed
    }
}

/// a plan played out, and the first year its money doesn't cover.
struct Course {
    years: Vec<Year>,
    runs_out: Option<i64>,
}

/// `value * part / whole`, rounded half away from zero.
fn scale(value: i128, part: i128, whole: i128) -> i128 {
    let product = value * part;
    (product + product.signum() * whole / 2) / whole
}

/// a month of a loan: the interest on it and what is paid, taken off what is owed.
fn pay(debt: &mut Debt) -> i128 {
    if debt.payment <= 0 {
        return 0;
    }
    // a payment below the interest leaves the loan where it is, or decades of it would swamp the rest
    let interest = scale(debt.owed, debt.rate.into(), WHOLE * 12).min(debt.payment);
    let paid = debt.payment.min(debt.owed + interest);
    debt.owed += interest - paid;
    paid
}

/// the monthly payment that ends a loan on time, rounded up so no cent is left over.
fn payment(owed: i128, rate: i64, years: i64) -> i128 {
    let months = i128::from(years * 12);
    if rate == 0 {
        return (owed + months - 1) / months;
    }
    let mut grown = LEVEL;
    for _ in 0..months {
        grown = scale(grown, WHOLE * 12 + i128::from(rate), WHOLE * 12);
    }
    let (above, below) = (
        owed * i128::from(rate) * grown,
        WHOLE * 12 * (grown - LEVEL),
    );
    above / below + 1
}

/// fills an overdrawn cash pot from the others, in order. returns the tax that took.
fn cover(pots: &mut [i128; 5], tax: i64) -> i128 {
    let mut taxed = 0;
    for pot in 1..POTS.len() {
        let short = -pots[CASH];
        if short <= 0 {
            break;
        }
        let kept = WHOLE - if pot == RETIRE { i128::from(tax) } else { 0 };
        // rounded up, so the gap is closed to the cent
        let taken = ((short * WHOLE + kept - 1) / kept).min(pots[pot].max(0));
        let arrives = (taken * kept / WHOLE).min(short);
        pots[pot] -= taken;
        pots[CASH] += arrives;
        taxed += taken - arrives;
    }
    taxed
}

/// plays a plan out year by year up to `last`. everything inside is in the money of its own year,
/// and only the answer is brought back to today's.
fn simulate(plan: &Plan, start: &Start, today: Day, last: i64) -> Course {
    let (first, month, _) = to_ymd(today);
    let (mut pots, mut debts, mut home) = (start.pots, start.debts.clone(), 0_i128);
    let mut level = LEVEL;
    let mut course = Course {
        years: Vec::new(),
        runs_out: None,
    };
    for year in first..=last {
        // only what's left of this year is still to come
        let length = i128::from(from_ymd(year + 1, 1, 1) - from_ymd(year, 1, 1));
        let (days, months) = if year == first {
            (i128::from(from_ymd(year + 1, 1, 1) - today - 1), 12 - month)
        } else {
            (length, 12)
        };
        level += scale(level, i128::from(plan.inflation) * days, WHOLE * length);
        let priced = |cents: i64| scale(cents.into(), level, LEVEL);
        let yearly = |cents: i64| scale(priced(cents), days, length);

        for (pot, held) in pots.iter_mut().enumerate() {
            let rate = if matches!(POTS[pot], "cash" | "other") {
                plan.cash_growth
            } else {
                plan.growth
            };
            // an overdrawn pot earns nothing
            *held += scale((*held).max(0), i128::from(rate) * days, WHOLE * length);
        }
        home += scale(home, i128::from(plan.home_growth) * days, WHOLE * length);

        let (mut came, mut went, mut stopped) = (0, yearly(start.costs), 0);
        for event in &plan.events {
            // one from an earlier year already shows in the balances and the last twelve months
            if event.start < first || year < event.start {
                continue;
            }
            let runs = |until: Option<i64>| until.is_none_or(|until| year <= until);
            let mut move_money = |amount: i128| {
                if amount > 0 {
                    came += amount;
                } else {
                    went -= amount;
                }
            };
            match event.change {
                Change::Work { share, until } if runs(until) => stopped += share,
                Change::Yearly { amount, until } if runs(until) => move_money(yearly(amount)),
                Change::Once { amount } if year == event.start => move_money(priced(amount)),
                Change::Home {
                    price,
                    down,
                    rate,
                    years,
                } if year == event.start => {
                    let owed = priced(price) - priced(down);
                    home += priced(price);
                    move_money(-priced(down));
                    debts.push(Debt {
                        owed,
                        rate,
                        payment: payment(owed, rate, years),
                    });
                }
                _ => {}
            }
        }
        let working = i128::from(100 - stopped.min(100));
        came += scale(yearly(start.income), working, 100);
        pots[RETIRE] += scale(yearly(plan.paycheck), working, 100);
        for debt in &mut debts {
            went += (0..months).map(|_| pay(debt)).sum::<i128>();
        }

        pots[CASH] += came - went;
        went += cover(&mut pots, plan.tax);
        if pots[CASH] < 0 && course.runs_out.is_none() {
            course.runs_out = Some(year);
        }
        if let Some(keep) = plan.keep {
            let spare = (pots[CASH] - priced(keep)).max(0);
            pots[CASH] -= spare;
            pots[INVEST] += spare;
        }

        let now = |cents: i128| {
            let cents = scale(cents, LEVEL, level);
            cents.clamp(i64::MIN.into(), i64::MAX.into()) as i64
        };
        course.years.push(Year {
            year,
            pots: pots.map(now),
            home: now(home),
            owed: now(debts.iter().map(|debt| debt.owed).sum()),
            came: now(came),
            went: now(went),
        });
    }
    course
}

/// what the last full months say about a usual year, in cents.
struct Usual {
    months: i64,
    income: i64,
    /// without what went to loans
    costs: i64,
    /// a month's payments on each loan entered by hand, by its account
    by_hand: Vec<(String, i64)>,
    /// a month's payments on all the loans banks report. they don't say which is whose
    by_bank: i64,
    /// money in that nobody has sorted
    unsorted: i64,
}

/// reads the last full months, up to a year of them. nothing without any.
fn usual(db: &Db, today: Day) -> Result<Option<Usual>, String> {
    let to = month_start(today, 0);
    let Some(oldest) = oldest_day(db)? else {
        return Ok(None);
    };
    let full = |back: &i64| oldest <= month_start(today, -back) + SLACK;
    let Some(months) = (1..=MONTHS).rev().find(full) else {
        return Ok(None);
    };
    let from = month_start(today, -months);
    // a loan's payment may have started lately, so it is averaged over the months that had one
    let sql = format!(
        "SELECT kind, CASE WHEN kind = 'income' OR loan IS NULL THEN '' WHEN loan = id THEN 'bank'
                ELSE loan END AS debt, SUM(amount),
            COUNT(DISTINCT strftime('%Y-%m', day * 86400, 'unixepoch'))
        FROM ledger WHERE day >= ? AND day < ? AND kind IN ('spend', 'income')
            AND NOT (kind = 'income' AND plaid_category IN {RETURNS})
        GROUP BY kind, debt"
    );
    let mut found = Usual {
        months,
        income: 0,
        costs: 0,
        by_hand: Vec::new(),
        by_bank: 0,
        unsorted: unsorted_in(db, from, to)?,
    };
    for row in db.rows(&sql, &[from.into(), to.into()])? {
        let (debt, sum) = (row.text(1), row.int(2));
        match (row.text(0).as_str(), debt.as_str()) {
            // money in is stored negative
            ("income", _) => found.income = -sum * 12 / months,
            (_, "") => found.costs = sum * 12 / months,
            (_, "bank") => found.by_bank = (sum / row.int(3)).max(0),
            _ => found.by_hand.push((debt, (sum / row.int(3)).max(0))),
        }
    }
    Ok(Some(found))
}

/// splits the accounts that count into pots and debts, and names the loans that can't be paid down.
fn begin(
    db: &Db,
    all: &[Account],
    off: &HashSet<String>,
    usual: Option<&Usual>,
) -> Result<(Start, Vec<String>), String> {
    let mut start = Start::default();
    let mut stuck = Vec::new();
    let on = |account: &Account| !off.contains(&account.id);
    for account in all.iter().filter(|account| on(account) && !account.is_loan) {
        // a card is taken to be paid in full, so it comes off cash
        let (kind, sign) = match account.kind {
            "owed" => ("cash", -1),
            kind => (kind, 1),
        };
        let pot = POTS.iter().position(|pot| *pot == kind).unwrap_or(CASH);
        start.pots[pot] += i128::from(sign * account.balance);
    }
    start.income = usual.map_or(0, |usual| usual.income);
    start.costs = usual.map_or(0, |usual| usual.costs);

    let bills = loans::all(db)?;
    let typed = |account: &Account| bills.iter().find(|bill| bill.id == account.id);
    let from_bank: i64 = all
        .iter()
        .filter(|account| account.is_loan && typed(account).is_none())
        .map(|account| account.balance.max(0))
        .sum();
    for account in all.iter().filter(|account| account.is_loan) {
        let owed = account.balance.max(0);
        // one that is paid off has no more payments
        if owed == 0 {
            continue;
        }
        let bill = typed(account);
        let payment = match (bill, usual) {
            (_, None) => 0,
            (Some(bill), Some(usual)) => {
                let mine = usual.by_hand.iter().find(|(id, _)| *id == bill.id);
                mine.map_or(0, |(_, payment)| *payment)
            }
            (None, Some(usual)) => {
                scale(usual.by_bank.into(), owed.into(), from_bank.into()) as i64
            }
        };
        if !on(account) {
            // the debt is left out, but the money still leaves
            start.costs += payment * 12;
            continue;
        }
        // several loans on a bill count as one, at the average of their rates
        let rate = bill.map(|bill| {
            let whole: i64 = bill.parts.iter().map(|part| part.balance).sum();
            let sum = bill.parts.iter();
            let sum: i128 = sum
                .map(|p| i128::from(p.balance) * i128::from(p.rate))
                .sum();
            (sum / i128::from(whole.max(1))) as i64
        });
        if payment == 0 {
            stuck.push(account.name.clone());
        }
        start.debts.push(Debt {
            owed: owed.into(),
            // filled in from the plan when it's a bank's
            rate: rate.unwrap_or(-1),
            payment: payment.into(),
        });
    }
    Ok((start, stuck))
}

/// the accounts you turned off.
fn skipped(db: &Db) -> Result<HashSet<String>, String> {
    let rows = db.rows("SELECT account_id FROM forecast_skips", &[])?;
    Ok(rows.iter().map(|row| row.text(0)).collect())
}

/// saves which accounts are off. false when one of them doesn't exist, and then nothing changes.
pub fn skip(db: &Db, off: &[&str]) -> Result<bool, String> {
    let known = accounts(db)?;
    if !off.iter().all(|id| known.iter().any(|one| one.id == *id)) {
        return Ok(false);
    }
    db.atomic(|| {
        // one that isn't on the page now, like at a disconnected bank, keeps its choice
        for account in &known {
            let sql = "DELETE FROM forecast_skips WHERE account_id = ?";
            db.run(sql, &[account.id.as_str().into()])?;
        }
        for id in off {
            let sql = "INSERT INTO forecast_skips VALUES (?) ON CONFLICT DO NOTHING";
            db.run(sql, &[(*id).into()])?;
        }
        Ok(true)
    })
}

/// the year you were born, if you said so. every plan shares it.
fn born(db: &Db) -> Result<Option<i64>, String> {
    Ok(meta(db, "born")?.and_then(|year| year.parse().ok()))
}

/// every saved plan with its events, in the order they were added.
pub fn plans(db: &Db) -> Result<Vec<Plan>, String> {
    let sql = "SELECT id, name, growth, cash_growth, home_growth, inflation, loan_rate, tax,
        end_age, paycheck, income, costs, keep FROM forecasts ORDER BY id";
    let mut list = Vec::new();
    for row in db.rows(sql, &[])? {
        let sql = "SELECT kind, name, start, until, amount, share, down, rate, years
            FROM forecast_events WHERE forecast_id = ? ORDER BY start, place";
        let events = db.rows(sql, &[row.int(0).into()])?;
        let events = events.iter().map(|event| {
            let (until, amount) = (event.opt_int(3), event.int(4));
            Event {
                name: event.text(1),
                start: event.int(2),
                change: match event.text(0).as_str() {
                    "work" => Change::Work {
                        share: event.int(5),
                        until,
                    },
                    "yearly" => Change::Yearly { amount, until },
                    "home" => Change::Home {
                        price: amount,
                        down: event.int(6),
                        rate: event.int(7),
                        years: event.int(8),
                    },
                    _ => Change::Once { amount },
                },
            }
        });
        list.push(Plan {
            id: Some(row.int(0)),
            name: row.text(1),
            growth: row.int(2),
            cash_growth: row.int(3),
            home_growth: row.int(4),
            inflation: row.int(5),
            loan_rate: row.int(6),
            tax: row.int(7),
            end_age: row.int(8),
            paycheck: row.int(9),
            income: row.opt_int(10),
            costs: row.opt_int(11),
            keep: row.opt_int(12),
            events: events.collect(),
        });
    }
    Ok(list)
}

/// adds a plan, or replaces one with all its events. nothing when the one to replace is gone.
pub fn save(db: &Db, plan: &Plan, born: Option<i64>) -> Result<Option<i64>, String> {
    db.atomic(|| {
        let values = [
            plan.name.as_str().into(),
            plan.growth.into(),
            plan.cash_growth.into(),
            plan.home_growth.into(),
            plan.inflation.into(),
            plan.loan_rate.into(),
            plan.tax.into(),
            plan.end_age.into(),
            plan.paycheck.into(),
            plan.income.into(),
            plan.costs.into(),
            plan.keep.into(),
            // a null id is given a number, and matches nothing when replacing
            plan.id.into(),
        ];
        let sql = if plan.id.is_some() {
            "UPDATE forecasts SET name = ?, growth = ?, cash_growth = ?, home_growth = ?,
                inflation = ?, loan_rate = ?, tax = ?, end_age = ?, paycheck = ?, income = ?,
                costs = ?, keep = ? WHERE id = ? RETURNING id"
        } else {
            "INSERT INTO forecasts (name, growth, cash_growth, home_growth, inflation, loan_rate,
                tax, end_age, paycheck, income, costs, keep, id)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id"
        };
        let Some(id) = db.rows(sql, &values)?.first().map(|row| row.int(0)) else {
            return Ok(None);
        };
        match born {
            Some(year) => set_meta(db, "born", &year.to_string())?,
            None => db
                .run("DELETE FROM meta WHERE key = 'born'", &[])
                .map(|_| ())?,
        }
        let old = "DELETE FROM forecast_events WHERE forecast_id = ?";
        db.run(old, &[id.into()])?;
        for (place, event) in (0_i64..).zip(&plan.events) {
            let (kind, until, amount, share, down, rate, years) = event.change.columns();
            db.run(
                "INSERT INTO forecast_events VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                &[
                    id.into(),
                    place.into(),
                    kind.into(),
                    event.name.as_str().into(),
                    event.start.into(),
                    until.into(),
                    amount.into(),
                    share.into(),
                    down.into(),
                    rate.into(),
                    years.into(),
                ],
            )?;
        }
        Ok(Some(id))
    })
}

/// forgets a plan and its events.
pub fn remove(db: &Db, id: i64) -> Result<(), String> {
    let sql = "DELETE FROM forecasts WHERE id = ?";
    db.run(sql, &[id.into()]).map(|_| ())
}

impl Change {
    /// kind, until, amount, share, down payment, rate and years. zero where it has none.
    fn columns(&self) -> (&'static str, Option<i64>, i64, i64, i64, i64, i64) {
        match *self {
            Change::Work { share, until } => ("work", until, 0, share, 0, 0, 0),
            Change::Yearly { amount, until } => ("yearly", until, amount, 0, 0, 0, 0),
            Change::Once { amount } => ("once", None, amount, 0, 0, 0, 0),
            Change::Home {
                price,
                down,
                rate,
                years,
            } => ("home", None, price, 0, down, rate, years),
        }
    }
}

impl Event {
    fn json(&self, this_year: i64) -> Json {
        let (kind, until, amount, share, down, rate, years) = self.change.columns();
        obj([
            ("kind", kind.into()),
            ("name", self.name.as_str().into()),
            ("start", self.start.into()),
            ("until", until.into()),
            ("amount", amount.into()),
            ("share", share.into()),
            ("down", down.into()),
            ("rate", rate.into()),
            ("years", years.into()),
            // it no longer changes anything here
            ("past", (self.start < this_year).into()),
        ])
    }
}

/// one plan with its settings and how it plays out.
fn played(plan: &Plan, start: &Start, today: Day, last: i64) -> Json {
    let mut start = start.clone();
    start.income = plan.income.unwrap_or(start.income);
    start.costs = plan.costs.unwrap_or(start.costs);
    for debt in start.debts.iter_mut().filter(|debt| debt.rate < 0) {
        debt.rate = plan.loan_rate;
    }
    let course = simulate(plan, &start, today, last);
    let strays = |by: i64| -> Vec<Json> {
        let other = Plan {
            growth: plan.growth + by,
            ..plan.clone()
        };
        let years = simulate(&other, &start, today, last).years;
        years.iter().map(|year| year.total().into()).collect()
    };
    let years = course.years.iter().map(|year| {
        let mut line = vec![
            ("year".to_string(), year.year.into()),
            ("total".to_string(), year.total().into()),
            ("home".to_string(), year.home.into()),
            ("owed".to_string(), year.owed.into()),
            ("came".to_string(), year.came.into()),
            ("went".to_string(), year.went.into()),
        ];
        let pots = POTS.iter().zip(year.pots);
        line.extend(pots.map(|(pot, cents)| ((*pot).to_string(), cents.into())));
        Json::Obj(line)
    });
    let this_year = to_ymd(today).0;
    let events = plan.events.iter().map(|event| event.json(this_year));
    obj([
        ("id", plan.id.into()),
        ("name", plan.name.as_str().into()),
        ("growth", plan.growth.into()),
        ("cash_growth", plan.cash_growth.into()),
        ("home_growth", plan.home_growth.into()),
        ("inflation", plan.inflation.into()),
        ("loan_rate", plan.loan_rate.into()),
        ("tax", plan.tax.into()),
        ("end_age", plan.end_age.into()),
        ("paycheck", plan.paycheck.into()),
        ("income", plan.income.into()),
        ("costs", plan.costs.into()),
        ("keep", plan.keep.into()),
        ("events", events.collect::<Vec<Json>>().into()),
        ("years", years.collect::<Vec<Json>>().into()),
        ("low", strays(-SPREAD).into()),
        ("high", strays(SPREAD).into()),
        ("runs_out", course.runs_out.into()),
    ])
}

/// everything on the forecast page, both tabs. without a saved plan it shows the usual settings.
pub fn forecast(db: &Db, today: Day) -> Result<Json, String> {
    let (all, off, born) = (accounts(db)?, skipped(db)?, born(db)?);
    let usual = usual(db, today)?;
    let (start, stuck) = begin(db, &all, &off, usual.as_ref())?;
    let mut plans = plans(db)?;
    if plans.is_empty() {
        plans.push(Plan::default());
    }
    let this_year = to_ymd(today).0;
    let owed: i128 = start.debts.iter().map(|debt| debt.owed).sum();
    let total = start.pots.iter().sum::<i128>() - owed;
    let list = all.iter().map(|account| {
        obj([
            ("id", account.id.as_str().into()),
            ("name", account.name.as_str().into()),
            ("mask", account.mask.as_str().into()),
            ("bank", account.bank.as_str().into()),
            ("kind", account.kind.into()),
            ("balance", account.balance.into()),
            ("on", (!off.contains(&account.id)).into()),
        ])
    });
    let list: Vec<Json> = list.collect();
    let plans = plans.iter().map(|plan| {
        let last = born.map_or(this_year + USUAL_YEARS, |born| born + plan.end_age);
        // a plan that ends before next year would have nothing to draw
        let last = last.clamp(this_year + 1, this_year + MAX_YEARS);
        played(plan, &start, today, last)
    });
    let plans: Vec<Json> = plans.collect();
    let loan_payments: i128 = start.debts.iter().map(|debt| debt.payment * 12).sum();
    let from = usual.as_ref().map(|usual| {
        obj([
            ("months", usual.months.into()),
            ("income", start.income.into()),
            ("costs", start.costs.into()),
            ("loans", (loan_payments as i64).into()),
            ("unsorted", usual.unsorted.into()),
        ])
    });
    Ok(obj([
        ("banks", banks(db)?),
        ("today", format(today).into()),
        ("born", born.into()),
        ("total", (total as i64).into()),
        ("usual", from.into()),
        ("accounts", list.into()),
        // loans with no payment to go by, so they stay as they are
        (
            "stuck",
            stuck
                .into_iter()
                .map(Json::from)
                .collect::<Vec<Json>>()
                .into(),
        ),
        ("plans", plans.into()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::{CASH, Change, Course, Debt, Event, INVEST, MAX_YEARS, Plan, RETIRE, Start};
    use super::{payment, simulate};
    use crate::date::{Day, parse};

    /// the last day of a year, so the first step has nothing left to come.
    fn eve() -> Day {
        parse("2026-12-31").expect("valid")
    }

    /// no growth, no inflation and no tax, so every number can be checked by hand.
    fn still(events: Vec<Event>) -> Plan {
        Plan {
            growth: 0,
            cash_growth: 0,
            home_growth: 0,
            inflation: 0,
            tax: 0,
            events,
            ..Plan::default()
        }
    }

    fn event(start: i64, change: Change) -> Event {
        Event {
            name: "Event".to_string(),
            start,
            change,
        }
    }

    fn start(cash: i128, income: i64, costs: i64) -> Start {
        Start {
            pots: [cash, 0, 0, 0, 0],
            debts: Vec::new(),
            income,
            costs,
        }
    }

    fn totals(course: &Course) -> Vec<i64> {
        course.years.iter().map(super::Year::total).collect()
    }

    #[test]
    fn adds_what_is_left_over_each_year() {
        let course = simulate(&still(vec![]), &start(1_000, 500, 300), eve(), 2029);
        assert_eq!(totals(&course), [1_000, 1_200, 1_400, 1_600]);
        assert_eq!(course.runs_out, None);
        // half of a year brings half as much
        let half = parse("2026-07-02").expect("valid");
        let course = simulate(&still(vec![]), &start(0, 36_500, 0), half, 2027);
        assert_eq!(totals(&course), [18_200, 54_700]);
    }

    #[test]
    fn growth_and_inflation_compound_in_todays_money() {
        let mut plan = still(vec![]);
        plan.cash_growth = 10_000;
        let course = simulate(&plan, &start(10_000, 0, 0), eve(), 2028);
        assert_eq!(totals(&course), [10_000, 11_000, 12_100]);
        // growing as fast as prices is standing still, and so is income that keeps up
        plan.inflation = 10_000;
        let course = simulate(&plan, &start(10_000, 500, 500), eve(), 2046);
        assert!(
            totals(&course)
                .iter()
                .all(|total| (total - 10_000).abs() <= 1)
        );
        assert_eq!((course.years[20].came, course.years[20].went), (500, 500));
    }

    #[test]
    fn a_loan_ends_and_so_do_its_payments() {
        let mut begin = start(0, 24_000, 0);
        begin.debts.push(Debt {
            owed: 18_000,
            rate: 0,
            payment: 1_000,
        });
        let course = simulate(&still(vec![]), &begin, eve(), 2029);
        let owed: Vec<i64> = course.years.iter().map(|year| year.owed).collect();
        let went: Vec<i64> = course.years.iter().map(|year| year.went).collect();
        assert_eq!(
            (owed, went),
            (vec![18_000, 6_000, 0, 0], vec![0, 12_000, 6_000, 0])
        );
        // too small to cover the interest, or not paid at all: it stays
        for payment in [1, 0] {
            begin.debts[0] = Debt {
                owed: 18_000,
                rate: 100_000,
                payment,
            };
            assert_eq!(
                simulate(&still(vec![]), &begin, eve(), 2040).years[14].owed,
                18_000
            );
        }
    }

    #[test]
    fn a_mortgage_is_paid_off_on_time() {
        // $300,000 at 6% over 30 years is $1,798.65 a month by any calculator
        assert!((179_865..=179_866).contains(&payment(30_000_000, 6_000, 30)));
        assert_eq!(payment(1_201, 0, 1), 101);
        let home = Change::Home {
            price: 40_000_000,
            down: 10_000_000,
            rate: 6_000,
            years: 30,
        };
        let begin = start(10_000_000, 3_000_000, 0);
        let course = simulate(&still(vec![event(2027, home)]), &begin, eve(), 2058);
        assert_eq!((course.years[0].home, course.years[0].owed), (0, 0));
        assert_eq!(course.years[1].home, 40_000_000);
        assert!(course.years[29].owed > 0);
        assert_eq!((course.years[30].owed, course.years[31].went), (0, 0));
    }

    #[test]
    fn a_gap_uses_up_accounts_in_order() {
        let mut plan = still(vec![]);
        plan.tax = 20_000;
        let mut begin = start(100, 0, 100);
        begin.pots = [100, 100, 100, 250, 100];
        let course = simulate(&plan, &begin, eve(), 2033);
        let pots: Vec<[i64; 5]> = course.years.iter().map(|year| year.pots).collect();
        assert_eq!(pots[1], [0, 100, 100, 250, 100]);
        assert_eq!(pots[3], [0, 0, 0, 250, 100]);
        // a hundred after tax takes 125
        assert_eq!((pots[4], course.years[4].went), ([0, 0, 0, 125, 100], 125));
        assert_eq!(pots[6], [0, 0, 0, 0, 0]);
        assert_eq!((pots[7][CASH], course.runs_out), (-100, Some(2033)));
    }

    #[test]
    fn work_can_stop_in_part_or_for_a_while() {
        let part = |share, until| Change::Work { share, until };
        let events = vec![
            event(2028, part(60, None)),
            event(2029, part(100, Some(2029))),
            // it was already so before the figures began
            event(2020, part(100, None)),
        ];
        let mut plan = still(events);
        plan.paycheck = 10;
        let course = simulate(&plan, &start(0, 100, 0), eve(), 2030);
        assert_eq!(totals(&course), [0, 110, 154, 154, 198]);
        assert_eq!(course.years[4].pots[RETIRE], 18);
    }

    #[test]
    fn amounts_come_once_or_every_year() {
        let yearly = Change::Yearly {
            amount: -50,
            until: Some(2028),
        };
        let events = vec![
            event(2027, yearly),
            event(2028, Change::Once { amount: 30 }),
        ];
        let course = simulate(&still(events), &start(1_000, 0, 0), eve(), 2029);
        assert_eq!(totals(&course), [1_000, 950, 930, 930]);
    }

    #[test]
    fn spare_cash_is_invested() {
        let mut plan = still(vec![]);
        plan.keep = Some(300);
        let course = simulate(&plan, &start(200, 200, 0), eve(), 2028);
        assert_eq!(course.years[2].pots[CASH], 300);
        assert_eq!(course.years[2].pots[INVEST], 300);
    }

    #[test]
    fn the_largest_plan_still_fits() {
        const MOST: i64 = 10_000_000_000;
        let home = Change::Home {
            price: MOST,
            down: 0,
            rate: 20_000,
            years: 40,
        };
        let mut plan = still((0..20).map(|_| event(2027, home.clone())).collect());
        (plan.growth, plan.cash_growth, plan.home_growth) = (17_000, 15_000, 15_000);
        (plan.inflation, plan.paycheck, plan.tax) = (10_000, MOST, 50_000);
        let mut begin = start(MOST.into(), MOST, 0);
        begin.pots = [i128::from(MOST) * 20; 5];
        let course = simulate(&plan, &begin, eve(), 2026 + MAX_YEARS);
        assert_eq!(course.years.len() as i64, MAX_YEARS + 1);
        plan.inflation = 0;
        begin.costs = MOST;
        simulate(&plan, &begin, eve(), 2026 + MAX_YEARS);
    }
}
