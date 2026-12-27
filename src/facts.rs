//! plain facts worth knowing about a month. all of it is arithmetic, none of it is ai.

use crate::categories::is_within;
use crate::date::{Day, format as format_day, month_start, to_ymd};
use std::collections::{BTreeMap, HashMap};
use crate::json::{Json, obj};
use crate::plan::limits;
use crate::sqlite::{Db, Row};
use crate::own::Names;

/// how many earlier months "usual" is based on
const USUAL_MONTHS: i64 = 3;
/// smaller differences than this aren't news
const MIN_CHANGE: i64 = 4000;
const BIG_PURCHASE: i64 = 10_000;
const MAX_FACTS: usize = 8;
/// a limit you set yourself outranks anything worked out from habits
const LIMIT_SCORE: i64 = 1_000_000;
/// a charge older than this no longer counts as running
const RUNNING: Day = 35;

/// one sentence, with a score for how much it matters.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub id: String,
    pub text: String,
    score: i64,
}

/// a stretch of days, end not included.
#[derive(Clone, Copy)]
pub struct Span {
    pub from: Day,
    pub to: Day,
}

/// cents as $1,234.56.
fn money(cents: i64) -> String {
    let whole = (cents.abs() / 100).to_string();
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!(
        "{}${grouped}.{:02}",
        if cents < 0 { "-" } else { "" },
        cents.abs() % 100
    )
}

/// cents as whole dollars.
fn dollars(cents: i64) -> String {
    let rounded = (cents + 50 * cents.signum()) / 100 * 100;
    money(rounded).trim_end_matches(".00").to_string()
}

/// a day like dec 23.
fn short_day(day: Day) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, month, date) = to_ymd(day);
    format!("{} {date}", NAMES[(month - 1) as usize])
}

/// spending per category over some days.
pub fn category_totals(db: &Db, span: Span) -> Result<HashMap<String, i64>, String> {
    let sql = "SELECT category, SUM(amount) FROM ledger
        WHERE kind = 'spend' AND day >= ? AND day < ? GROUP BY category";
    let rows = db.rows(sql, &[span.from.into(), span.to.into()])?;
    Ok(rows.iter().map(|row| (row.text(0), row.int(1))).collect())
}

/// the part of those totals that belongs to one group or category.
pub fn total_in(totals: &HashMap<String, i64>, outer: &str) -> i64 {
    let inside = totals.iter().filter(|(slug, _)| is_within(slug, outer));
    inside.map(|(_, total)| total).sum()
}

/// spending per group over some days.
pub fn group_totals(db: &Db, span: Span) -> Result<HashMap<String, i64>, String> {
    let mut totals = HashMap::new();
    for (slug, total) in category_totals(db, span)? {
        let group = slug.split('.').next().unwrap_or_default().to_string();
        *totals.entry(group).or_insert(0) += total;
    }
    Ok(totals)
}

/// the first day anything is known about.
pub fn oldest_day(db: &Db) -> Result<Option<Day>, String> {
    let rows = db.rows("SELECT MIN(day) FROM transactions", &[])?;
    Ok(rows.first().and_then(|row| row.opt_int(0)))
}

/// groups and categories that went past the limit set for them.
fn over_limit(db: &Db, month: Span) -> Result<Vec<Fact>, String> {
    let (names, spent) = (Names::load(db)?, category_totals(db, month)?);
    let mut limits: Vec<(String, i64)> = limits(db)?.into_iter().collect();
    limits.sort();
    let over = limits.into_iter().filter_map(|(slug, limit)| {
        let over = total_in(&spent, &slug) - limit;
        (over > 0).then(|| Fact {
            id: format!("limit-{slug}"),
            text: format!(
                "{}: {} over your {} limit.",
                names.title(&slug),
                money(over),
                money(limit)
            ),
            score: LIMIT_SCORE + over,
        })
    });
    Ok(over.collect())
}

/// groups that are well above or below the same days of earlier months.
fn unusual_groups(db: &Db, month: Span) -> Result<Vec<Fact>, String> {
    let Some(oldest) = oldest_day(db)? else {
        return Ok(vec![]);
    };
    let mut earlier = Vec::new();
    for back in 1..=USUAL_MONTHS {
        let from = month_start(month.from, -back);
        // a month we only saw part of would drag "usual" down
        if oldest <= from {
            let to = (from + (month.to - month.from)).min(month_start(from, 1));
            earlier.push(group_totals(db, Span { from, to })?);
        }
    }
    if earlier.len() < 2 {
        return Ok(vec![]);
    }
    let now = group_totals(db, month)?;
    let is_part = month.to < month_start(month.from, 1);
    let when = if is_part {
        "usual by this point in the month"
    } else {
        "usual"
    };
    let mut facts = Vec::new();
    let names = Names::load(db)?;
    for (slug, name) in names.spending() {
        let spent = now.get(slug).copied().unwrap_or(0);
        let sum: i64 = earlier
            .iter()
            .map(|month| month.get(slug).unwrap_or(&0))
            .sum();
        let usual = sum / earlier.len() as i64;
        let change = spent - usual;
        if change.abs() < MIN_CHANGE || change.abs() * 4 < usual.abs() {
            continue;
        }
        let direction = if change > 0 { "more" } else { "less" };
        let amount = dollars(change.abs());
        let text = format!(
            "{name}: {} so far, {amount} {direction} than {when}.",
            dollars(spent)
        );
        let text = if is_part {
            text
        } else {
            text.replace(" so far", "")
        };
        facts.push(Fact {
            id: format!("group-{slug}"),
            text,
            score: change.abs(),
        });
    }
    Ok(facts)
}

/// a charge that comes back every month.
pub struct Repeat {
    key: String,
    pub merchant: String,
    pub category: String,
    pub account: String,
    pub amount: i64,
    before: i64,
    pub day: Day,
    /// the two charges before the latest were identical, so this is a set price
    is_fixed: bool,
}

/// finds merchants whose last three charges were about a month apart and of similar size.
/// one that has been quiet for more than `quiet` days is taken as cancelled.
pub fn repeats(db: &Db, until: Day, quiet: Day) -> Result<Vec<Repeat>, String> {
    let sql = "SELECT merchant_key, merchant, amount, day, category, account_id FROM ledger
        WHERE kind = 'spend' AND amount > 0 AND day >= ? AND day < ? ORDER BY day";
    let mut charges: BTreeMap<String, Vec<(Row, i64, Day)>> = BTreeMap::new();
    // two gaps of up to 35 days have to fit before the quiet stretch
    for row in db.rows(sql, &[(until - 75 - quiet).into(), until.into()])? {
        let (key, amount, day) = (row.text(0), row.int(2), row.int(3));
        charges.entry(key).or_default().push((row, amount, day));
    }
    let mut found = Vec::new();
    for (key, list) in charges {
        let [.., first, second, last] = list.as_slice() else {
            continue;
        };
        let monthly = |a: Day, b: Day| (25..=35).contains(&(b - a));
        let similar = |a: i64, b: i64| (a - b).abs() * 4 <= a.max(b);
        if monthly(first.2, second.2)
            && monthly(second.2, last.2)
            && similar(first.1, second.1)
            && similar(second.1, last.1)
            // still running, not something cancelled a while ago
            && until - last.2 <= quiet
        {
            found.push(Repeat {
                key,
                merchant: last.0.text(1),
                category: last.0.text(4),
                account: last.0.text(5),
                amount: last.1,
                before: second.1,
                day: last.2,
                is_fixed: first.1 == second.1,
            });
        }
    }
    Ok(found)
}

/// everything worth saying about a month, most important first.
pub fn find(db: &Db, month: Span) -> Result<Vec<Fact>, String> {
    let mut facts = unusual_groups(db, month)?;
    facts.extend(over_limit(db, month)?);
    let repeats = repeats(db, month.to, RUNNING)?;
    for (i, repeat) in repeats.iter().enumerate() {
        let rise = repeat.amount - repeat.before;
        if repeat.is_fixed && rise >= 50 && repeat.day >= month.from {
            facts.push(Fact {
                id: format!("price-{i}"),
                text: format!(
                    "{} went up from {} to {}.",
                    repeat.merchant,
                    money(repeat.before),
                    money(repeat.amount)
                ),
                // a rise is paid every month, so count a year of it
                score: rise * 12 + MIN_CHANGE,
            });
        }
    }
    if repeats.len() >= 2 {
        let total: i64 = repeats.iter().map(|repeat| repeat.amount).sum();
        let count = repeats.len();
        let text = format!("{count} monthly charges add up to {}.", dollars(total));
        facts.push(Fact {
            id: "repeats".into(),
            text,
            score: MIN_CHANGE,
        });
    }
    let sql = "SELECT merchant_key, merchant, amount, day FROM ledger WHERE kind = 'spend'
        AND amount >= ? AND day >= ? AND day < ? ORDER BY amount DESC, day DESC LIMIT 20";
    let values = [BIG_PURCHASE.into(), month.from.into(), month.to.into()];
    let big = db.rows(sql, &values)?;
    let one_off = big
        .iter()
        .find(|row| repeats.iter().all(|repeat| repeat.key != row.text(0)));
    if let Some(row) = one_off {
        let (merchant, amount, day) = (row.text(1), money(row.int(2)), short_day(row.int(3)));
        let text = format!("The biggest one-off was {amount} at {merchant} on {day}.");
        facts.push(Fact {
            id: "biggest".into(),
            text,
            score: row.int(2) / 2,
        });
    }
    let sql = "SELECT SUM(amount) FROM ledger
        WHERE kind = 'spend' AND category = 'bills.fees' AND day >= ? AND day < ?";
    let fees = db.rows(sql, &[month.from.into(), month.to.into()])?;
    let fees = fees.first().map_or(0, |row| row.int(0));
    if fees > 0 {
        let text = format!("Bank fees and interest cost you {}.", money(fees));
        // fees are nearly always avoidable, so they rank above their size
        facts.push(Fact {
            id: "fees".into(),
            text,
            score: fees * 10,
        });
    }
    facts.sort_by(|a, b| b.score.cmp(&a.score).then(a.id.cmp(&b.id)));
    facts.truncate(MAX_FACTS);
    Ok(facts)
}

/// facts as json, which doubles as the fingerprint of what a summary was written about.
pub fn to_json(facts: &[Fact], month: Span) -> Json {
    let list = facts.iter().map(|fact| {
        obj([
            ("id", fact.id.as_str().into()),
            ("text", fact.text.as_str().into()),
        ])
    });
    obj([
        ("month", format_day(month.from).into()),
        ("facts", list.collect::<Vec<_>>().into()),
    ])
}

#[cfg(test)]
mod tests {
    use super::{dollars, money, short_day};

    #[test]
    fn writes_money() {
        assert_eq!(money(123_456_789), "$1,234,567.89");
        assert_eq!(money(-5), "-$0.05");
        assert_eq!(
            (dollars(99_950), dollars(12_049)),
            ("$1,000".into(), "$120".into())
        );
        assert_eq!((dollars(0), dollars(10_000)), ("$0".into(), "$100".into()));
        assert_eq!(short_day(0), "Jan 1");
    }
}
