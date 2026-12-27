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

/// what one month added up to.
#[derive(Default)]
struct Month {
    income: i64,
    spent: i64,
    groups: HashMap<String, i64>,
}

/// income, and spending by group, for each of the last months, oldest first.
fn months(db: &Db, oldest: Day, today: Day) -> Result<Vec<Json>, String> {
    // a category starts with its group, up to the first dot
    let sql = "SELECT day, kind, SUM(amount), SUBSTR(category, 1, INSTR(category || '.', '.') - 1)
        FROM ledger WHERE kind IN ('spend', 'income') AND day >= ? GROUP BY day, kind, 4";
    let mut totals: HashMap<Day, Month> = HashMap::new();
    for row in db.rows(sql, &[month_start(today, 1 - MONTHS).into()])? {
        let month = totals.entry(month_start(row.int(0), 0)).or_default();
        if row.text(1) == "income" {
            // money in is stored negative
            month.income -= row.int(2);
        } else {
            month.spent += row.int(2);
            *month.groups.entry(row.text(3)).or_default() += row.int(2);
        }
    }
    let names = Names::load(db)?;
    let known: HashMap<&str, &str> = names.spending().into_iter().collect();
    let none = Month::default();
    let starts = (0..MONTHS).rev().map(|back| month_start(today, -back));
    let seen = starts.filter(|from| month_start(*from, 1) > oldest);
    let list = seen.map(|from| {
        let month = totals.get(&from).unwrap_or(&none);
        // every group, so they add up to the total. what nobody has filed is one too
        let mut parts: Vec<(&String, &i64)> = month.groups.iter().collect();
        parts.sort();
        let groups = parts.into_iter().filter(|(_, total)| **total != 0);
        let groups = groups.map(|(slug, total)| {
            let name = known.get(slug.as_str()).copied().unwrap_or("Uncategorized");
            obj([
                ("slug", slug.as_str().into()),
                ("name", name.into()),
                ("total", (*total).into()),
            ])
        });
        let is_part = oldest > from + SLACK || month_start(from, 1) > today + 1;
        obj([
            ("month", format(from)[..7].into()),
            ("income", month.income.into()),
            ("spent", month.spent.into()),
            ("groups", groups.collect::<Vec<Json>>().into()),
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
