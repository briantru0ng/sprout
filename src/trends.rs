//! how months and years compare.

use crate::date::{Day, format, from_ymd, month_start, to_ymd};
use crate::facts::{Span, group_totals, oldest_day};
use crate::json::{Json, obj};
use std::collections::HashMap;
use crate::sqlite::Db;
use crate::own::Names;

const MONTHS: i64 = 12;
/// history starting this many days into a month or year still counts as all of it
const SLACK: Day = 6;

/// income and spending for each of the last months, oldest first.
fn months(db: &Db, oldest: Day, today: Day) -> Result<Vec<Json>, String> {
    let sql = "SELECT day, kind, SUM(amount) FROM ledger
        WHERE kind IN ('spend', 'income') AND day >= ? GROUP BY day, kind";
    let mut totals: HashMap<Day, (i64, i64)> = HashMap::new();
    for row in db.rows(sql, &[month_start(today, 1 - MONTHS).into()])? {
        let (income, spent) = totals.entry(month_start(row.int(0), 0)).or_default();
        if row.text(1) == "income" {
            // money in is stored negative
            *income -= row.int(2);
        } else {
            *spent += row.int(2);
        }
    }
    let starts = (0..MONTHS).rev().map(|back| month_start(today, -back));
    let seen = starts.filter(|from| month_start(*from, 1) > oldest);
    let list = seen.map(|from| {
        let (income, spent) = totals.get(&from).copied().unwrap_or_default();
        let is_part = oldest > from + SLACK || month_start(from, 1) > today + 1;
        obj([
            ("month", format(from)[..7].into()),
            ("income", income.into()),
            ("spent", spent.into()),
            ("part", is_part.into()),
        ])
    });
    Ok(list.collect())
}

/// this year so far beside the same dates last year, or nothing without that much history.
fn years(db: &Db, oldest: Day, today: Day) -> Result<Json, String> {
    let (year, month, date) = to_ymd(today);
    let from = from_ymd(year - 1, 1, 1);
    if oldest > from + SLACK {
        return Ok(Json::Null);
    }
    let last_day = month_start(from_ymd(year - 1, month, 1), 1);
    let to = (from_ymd(year - 1, month, 1) + date).min(last_day);
    let before = group_totals(db, Span { from, to })?;
    let this_year = Span {
        from: from_ymd(year, 1, 1),
        to: today + 1,
    };
    let now = group_totals(db, this_year)?;
    let names = Names::load(db)?;
    let groups = names.spending().into_iter().filter_map(|(slug, name)| {
        let of = |totals: &HashMap<String, i64>| totals.get(slug).copied().unwrap_or(0);
        let (now, before) = (of(&now), of(&before));
        (now != 0 || before != 0).then(|| {
            obj([
                ("slug", slug.into()),
                ("name", name.into()),
                ("now", now.into()),
                ("before", before.into()),
            ])
        })
    });
    Ok(obj([
        ("year", year.into()),
        ("groups", groups.collect::<Vec<Json>>().into()),
        ("now", now.values().sum::<i64>().into()),
        ("before", before.values().sum::<i64>().into()),
    ]))
}

/// the long view on the cash flow page.
pub fn trends(db: &Db, today: Day) -> Result<Json, String> {
    let oldest = oldest_day(db)?.unwrap_or(today);
    Ok(obj([
        ("months", months(db, oldest, today)?.into()),
        ("years", years(db, oldest, today)?),
    ]))
}
