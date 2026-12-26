//! monthly limits, and the bills that come back every month.

use crate::facts::{Repeat, Span, group_totals, oldest_day, repeats};
use crate::date::{Day, format, month_start, to_ymd};
use std::collections::{HashMap, HashSet};
use crate::categories::GROUPS;
use crate::json::{Json, obj};
use crate::report::banks;
use crate::sqlite::Db;

/// how long a bill can stay away before it counts as cancelled
const GONE_AFTER: Day = 62;
/// weekends and slow banks move a charge by a few days
const GRACE: Day = 5;
/// a pace from only a few days says nothing
const MIN_PACE_DAYS: Day = 7;
/// how many earlier months "usual" is based on
const USUAL_MONTHS: i64 = 3;

/// the limit for each group that has one, in cents.
pub fn limits(db: &Db) -> Result<HashMap<String, i64>, String> {
    let rows = db.rows("SELECT category, amount FROM limits", &[])?;
    Ok(rows.iter().map(|row| (row.text(0), row.int(1))).collect())
}

/// sets a group's limit, or removes it when there is no amount.
pub fn set_limit(db: &Db, group: &str, amount: Option<i64>) -> Result<(), String> {
    match amount {
        Some(amount) => db.run(
            "INSERT INTO limits VALUES (?, ?)
                ON CONFLICT(category) DO UPDATE SET amount = excluded.amount",
            &[group.into(), amount.into()],
        ),
        None => db.run("DELETE FROM limits WHERE category = ?", &[group.into()]),
    }
    .map(|_| ())
}

/// the same date a month later, or that month's last day if it is shorter.
fn next_month(day: Day) -> Day {
    let date = to_ymd(day).2;
    (month_start(day, 1) + date - 1).min(month_start(day, 2) - 1)
}

/// where a month's spending is heading. bills count once at their full price, and only the
/// rest is stretched over the month, or rent on the 1st would look like rent every day.
fn forecast(spent: i64, billed: i64, still_due: i64, day: Day, days: Day) -> i64 {
    let rest = spent - billed;
    let paced = if day >= MIN_PACE_DAYS && rest > 0 {
        rest * days / day
    } else {
        rest
    };
    billed + paced + still_due
}

/// average spending per group over the last full months, if there are any.
fn usual(db: &Db, month: Day) -> Result<Option<HashMap<String, i64>>, String> {
    let Some(oldest) = oldest_day(db)? else {
        return Ok(None);
    };
    let (mut sums, mut count) = (HashMap::<String, i64>::new(), 0);
    for back in 1..=USUAL_MONTHS {
        let from = month_start(month, -back);
        if oldest > from {
            break;
        }
        let to = month_start(from, 1);
        for (group, total) in group_totals(db, Span { from, to })? {
            *sums.entry(group).or_insert(0) += total;
        }
        count += 1;
    }
    sums.values_mut().for_each(|sum| *sum /= count.max(1));
    Ok((count > 0).then_some(sums))
}

/// what became of a bill's next charge.
fn state(bill: &Repeat, today: Day, silent: &HashSet<String>) -> &'static str {
    let next = next_month(bill.day);
    if today <= next + GRACE {
        "expected"
    } else if silent.contains(&bill.account) {
        // no news from a bank that isn't syncing doesn't mean the charge is missing
        "unknown"
    } else {
        "late"
    }
}

/// everything on the budget page.
pub fn plan(db: &Db, today: Day) -> Result<Json, String> {
    let from = month_start(today, 0);
    let to = month_start(today, 1);
    let accounts = |condition: &str| -> Result<HashSet<String>, String> {
        let sql = format!(
            "SELECT a.id FROM accounts a JOIN items i ON i.id = a.item_id WHERE {condition}"
        );
        Ok(db.rows(&sql, &[])?.iter().map(|row| row.text(0)).collect())
    };
    let closed = accounts("i.status = 'disconnected'")?;
    let silent = accounts("i.status <> 'ok'")?;
    let mut bills = repeats(db, today + 1, GONE_AFTER)?;
    bills.retain(|bill| !closed.contains(&bill.account));
    bills.sort_by_key(|bill| next_month(bill.day));

    let spent = group_totals(
        db,
        Span {
            from,
            to: today + 1,
        },
    )?;
    let (limits, usual) = (limits(db)?, usual(db, from)?);
    let groups = GROUPS.iter().map(|group| {
        let slug = group.slug;
        let spent = spent.get(slug).copied().unwrap_or(0);
        let sum = |wanted: &dyn Fn(&Repeat) -> bool| -> i64 {
            bills
                .iter()
                .filter(|bill| bill.category.split('.').next() == Some(slug) && wanted(bill))
                .map(|bill| bill.amount)
                .sum()
        };
        let billed = sum(&|bill| bill.day >= from);
        let still_due = sum(&|bill| {
            bill.day < from && next_month(bill.day) < to && state(bill, today, &silent) != "late"
        });
        let heading = forecast(spent, billed, still_due, today - from + 1, to - from);
        let usual = usual
            .as_ref()
            .map(|usual| usual.get(slug).copied().unwrap_or(0));
        obj([
            ("slug", slug.into()),
            ("name", group.name.into()),
            ("spent", spent.into()),
            ("limit", limits.get(slug).copied().into()),
            ("heading", heading.into()),
            ("usual", usual.into()),
        ])
    });
    let groups: Vec<Json> = groups.collect();
    let list = bills.iter().map(|bill| {
        obj([
            ("merchant", bill.merchant.as_str().into()),
            ("category", bill.category.as_str().into()),
            ("amount", bill.amount.into()),
            ("last", format(bill.day).into()),
            ("next", format(next_month(bill.day)).into()),
            ("state", state(bill, today, &silent).into()),
        ])
    });
    Ok(obj([
        ("month", format(from).into()),
        ("groups", groups.into()),
        ("bills", list.collect::<Vec<Json>>().into()),
        ("banks", banks(db)?),
    ]))
}

#[cfg(test)]
mod tests {
    use super::{forecast, next_month};
    use crate::date::parse;

    #[test]
    fn next_charge_stays_inside_its_month() {
        let day = |text| parse(text).expect("valid");
        assert_eq!(next_month(day("2026-01-31")), day("2026-02-28"));
        assert_eq!(next_month(day("2026-12-14")), day("2027-01-14"));
    }

    #[test]
    fn forecast_paces_only_everyday_spending() {
        // rent alone on day 10 of 30 stays rent
        assert_eq!(forecast(165_000, 165_000, 0, 10, 30), 165_000);
        // 100 a day on top, with a bill of 50 still to come
        assert_eq!(forecast(166_000, 165_000, 50, 10, 30), 168_050);
        // too early to tell, and refunds aren't a trend
        assert_eq!(forecast(500, 0, 0, 2, 30), 500);
        assert_eq!(forecast(-500, 0, 0, 10, 30), -500);
    }
}
