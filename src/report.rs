//! read-only questions the pages ask of the ledger.

use crate::categories::{GROUPS, UNCATEGORIZED, doubtful_move};
use crate::date::{Day, format, month_start, parse, to_ymd};
use crate::sqlite::{Db, Row, Val};
use crate::transfers::MAX_GAP;
use crate::json::{Json, obj};
use crate::http::Request;
use crate::own::Names;
use crate::ai::{Search, insights, month_so_far};

/// older oddities stay out of the review list, or the first import would flood it
const REVIEW_DAYS: Day = 60;
const PAGE: i64 = 100;

/// first day of the month named by `yyyy-mm`, or of the current month.
fn chosen_month(request: &Request, today: Day) -> Day {
    let named = request
        .param("month")
        .and_then(|month| parse(&format!("{month}-01")));
    named.unwrap_or_else(|| month_start(today, 0))
}

/// writes yyyy-mm.
fn month_name(day: Day) -> String {
    let (year, month, _) = to_ymd(day);
    format!("{year:04}-{month:02}")
}

/// one number from a query that returns one row.
fn number(db: &Db, sql: &str, values: &[Val]) -> Result<i64, String> {
    Ok(db.rows(sql, values)?.first().map_or(0, |row| row.int(0)))
}

/// running spending total for each day of a stretch.
fn running_total(db: &Db, from: Day, to: Day) -> Result<Vec<i64>, String> {
    let sql = "SELECT day, SUM(amount) FROM ledger
        WHERE kind = 'spend' AND day >= ? AND day < ? GROUP BY day";
    let mut days = vec![0; usize::try_from(to - from).unwrap_or(0)];
    for row in db.rows(sql, &[from.into(), to.into()])? {
        if let Some(day) = days.get_mut((row.int(0) - from) as usize) {
            *day = row.int(1);
        }
    }
    let mut total = 0;
    for day in &mut days {
        total += *day;
        *day = total;
    }
    Ok(days)
}

/// spending per group, biggest first, each with its subcategories.
fn by_group(db: &Db, from: Day, to: Day) -> Result<Json, String> {
    let sql = "SELECT category, SUM(amount), COUNT(*) FROM ledger
        WHERE kind = 'spend' AND day >= ? AND day < ? GROUP BY category ORDER BY 2 DESC";
    let rows = db.rows(sql, &[from.into(), to.into()])?;
    let names = Names::load(db)?;
    let mut groups: Vec<(i64, Json)> = Vec::new();
    let named = GROUPS.iter().map(|g| (g.slug, g.name));
    for (slug, name) in named.chain([(UNCATEGORIZED, "Uncategorized")]) {
        let inside: Vec<&Row> = rows
            .iter()
            .filter(|r| r.text(0).split('.').next() == Some(slug))
            .collect();
        if inside.is_empty() {
            continue;
        }
        let total: i64 = inside.iter().map(|row| row.int(1)).sum();
        let subs = inside.iter().map(|row| {
            let slug = row.text(0);
            obj([
                ("name", names.label(&slug).into()),
                ("slug", slug.into()),
                ("total", row.int(1).into()),
            ])
        });
        let entry = [
            ("slug", slug.into()),
            ("name", name.into()),
            ("total", total.into()),
            ("subs", subs.collect::<Vec<Json>>().into()),
        ];
        groups.push((total, obj(entry)));
    }
    groups.sort_by_key(|(total, _)| -total);
    Ok(groups
        .into_iter()
        .map(|(_, group)| group)
        .collect::<Vec<Json>>()
        .into())
}

/// everything on the home page.
pub fn home(db: &Db, request: &Request, today: Day) -> Result<Json, String> {
    let from = chosen_month(request, today);
    let (to, before) = (month_start(from, 1), month_start(from, -1));
    let is_current = from == month_start(today, 0);
    let this_month = running_total(db, from, if is_current { today + 1 } else { to })?;
    let last_month = running_total(db, before, from)?;
    // compare like with like: the same number of days into each month
    let index = if is_current {
        this_month.len()
    } else {
        last_month.len()
    };
    let same_point = index
        .min(last_month.len())
        .checked_sub(1)
        .map_or(0, |i| last_month[i]);
    let has_last_month = number(
        db,
        "SELECT EXISTS (SELECT 1 FROM transactions WHERE day < ?)",
        &[from.into()],
    )?;

    let income = "SELECT -SUM(amount) FROM ledger WHERE kind = 'income' AND day >= ? AND day < ?";
    let balance = "SELECT SUM(a.balance) FROM accounts a JOIN items i ON i.id = a.item_id
        WHERE i.status <> 'disconnected' AND a.currency = 'USD' AND a.type = ?";
    let of_type = |kind: &str| number(db, balance, &[kind.into()]);
    let (cash, owed) = (of_type("depository")?, of_type("credit")?);
    let net_worth = cash + of_type("investment")? + of_type("other")? - owed - of_type("loan")?;

    Ok(obj([
        ("month", month_name(from).into()),
        ("previous", month_name(before).into()),
        ("next", (!is_current).then(|| month_name(to)).into()),
        ("spent", this_month.last().copied().unwrap_or(0).into()),
        (
            "last_month_same_point",
            (has_last_month == 1).then_some(same_point).into(),
        ),
        (
            "income",
            number(db, income, &[from.into(), to.into()])?.into(),
        ),
        ("cash", cash.into()),
        ("owed", owed.into()),
        ("net_worth", net_worth.into()),
        (
            "net_worth_before",
            net_worth_on(db, month_start(today, 0))?.into(),
        ),
        (
            "days",
            this_month
                .into_iter()
                .map(Json::from)
                .collect::<Vec<_>>()
                .into(),
        ),
        (
            "last_days",
            last_month
                .into_iter()
                .map(Json::from)
                .collect::<Vec<_>>()
                .into(),
        ),
        ("groups", by_group(db, from, to)?),
        ("review", review(db, today)?),
        ("insights", insights(db, month_so_far(from, today))?),
        ("guesses", guesses(db, today)?),
        ("banks", banks(db)?),
    ]))
}

/// net worth on an earlier day, or nothing if any account has no balance that old.
/// a partial answer would show up as a fake jump.
fn net_worth_on(db: &Db, day: Day) -> Result<Option<i64>, String> {
    let rows = db.rows(
        "SELECT a.type, (SELECT b.balance FROM balances b WHERE b.account_id = a.id
                AND b.day <= ? ORDER BY b.day DESC LIMIT 1)
            FROM accounts a JOIN items i ON i.id = a.item_id
            WHERE i.status <> 'disconnected' AND a.currency = 'USD' AND a.balance IS NOT NULL",
        &[day.into()],
    )?;
    if rows.is_empty() {
        return Ok(None);
    }
    Ok(rows.iter().try_fold(0, |total, row| {
        let owed = ["credit", "loan"].contains(&row.text(0).as_str());
        row.opt_int(1).map(|balance| {
            if owed {
                total - balance
            } else {
                total + balance
            }
        })
    }))
}

/// the connections and their health.
pub fn banks(db: &Db) -> Result<Json, String> {
    let sql = "SELECT id, name, status, error, synced_at, complete FROM items
        WHERE status <> 'manual' ORDER BY created_at";
    let banks = db.rows(sql, &[])?.into_iter().map(|row| {
        obj([
            ("id", row.text(0).into()),
            ("name", row.text(1).into()),
            ("status", row.text(2).into()),
            ("error", row.text(3).into()),
            ("synced_at", row.opt_int(4).into()),
            ("complete", (row.int(5) == 1).into()),
        ])
    });
    Ok(banks.collect::<Vec<Json>>().into())
}

/// things only a person can decide.
fn review(db: &Db, today: Day) -> Result<Json, String> {
    let mut list = Vec::new();
    let suggested = "SELECT o.id, i.id, o.account, i.account, o.amount, o.day, o.merchant,
            o.mask, i.mask, i.day
        FROM transfers x JOIN ledger o ON o.id = x.out_id JOIN ledger i ON i.id = x.in_id
        WHERE x.status = 'suggested' AND o.posted >= ? ORDER BY o.day DESC";
    for row in db.rows(suggested, &[(today - REVIEW_DAYS).into()])? {
        list.push(obj([
            ("type", "transfer".into()),
            ("out_id", row.text(0).into()),
            ("in_id", row.text(1).into()),
            ("from", row.text(2).into()),
            ("to", row.text(3).into()),
            ("amount", row.int(4).into()),
            ("date", format(row.int(5)).into()),
            ("merchant", row.text(6).into()),
            ("from_mask", row.text(7).into()),
            ("to_mask", row.text(8).into()),
            ("arrived", format(row.int(9)).into()),
        ]));
    }
    let undecided = "SELECT id, merchant, account, amount, day, posted, category, plaid_category,
            mask, kind, (SELECT i.name FROM items i JOIN accounts a ON a.item_id = i.id
                WHERE a.id = l.account_id)
        FROM ledger l WHERE NOT decided AND NOT matched AND NOT pending AND posted >= ?
            AND account_type IN ('depository', 'credit') AND category IN ('move', 'uncategorized')
            AND NOT EXISTS (SELECT 1 FROM transfers x WHERE x.status = 'suggested'
                AND (x.out_id = l.id OR x.in_id = l.id))
        ORDER BY day DESC";
    for row in db.rows(undecided, &[(today - REVIEW_DAYS).into()])? {
        let is_move = row.text(6) == "move";
        // give the other half a few days to show up before asking
        let waiting = today - row.int(5) <= MAX_GAP;
        let bank_says = doubtful_move(&row.text(7));
        if is_move && (waiting || bank_says.is_none()) {
            continue;
        }
        list.push(obj([
            (
                "type",
                if is_move {
                    "one_sided"
                } else {
                    "uncategorized"
                }
                .into(),
            ),
            ("id", row.text(0).into()),
            ("merchant", row.text(1).into()),
            ("account", row.text(2).into()),
            ("amount", row.int(3).into()),
            ("date", format(row.int(4)).into()),
            ("bank_says", bank_says.into()),
            ("mask", row.text(8).into()),
            ("kind", row.text(9).into()),
            ("bank", row.text(10).into()),
        ]));
    }
    Ok(list.into())
}

/// merchants the local model filed, waiting for a yes. one line each, however many purchases.
fn guesses(db: &Db, today: Day) -> Result<Json, String> {
    let sql = "SELECT id, merchant, account, amount, MAX(day), category, COUNT(*)
        FROM ledger WHERE guessed AND kind = 'spend' AND posted >= ?
        GROUP BY merchant_key ORDER BY MAX(day) DESC LIMIT 12";
    let names = Names::load(db)?;
    let list = db
        .rows(sql, &[(today - REVIEW_DAYS).into()])?
        .into_iter()
        .map(|row| {
            let category = row.text(5);
            obj([
                ("id", row.text(0).into()),
                ("merchant", row.text(1).into()),
                ("account", row.text(2).into()),
                ("amount", row.int(3).into()),
                ("date", format(row.int(4)).into()),
                ("label", names.label(&category).into()),
                ("category", category.into()),
                ("count", row.int(6).into()),
            ])
        });
    Ok(list.collect::<Vec<Json>>().into())
}

/// runs a search that came from a question, and shows how it was understood.
pub fn answer(db: &Db, search: &Search, own: &Names) -> Result<Json, String> {
    let mut filter = "WHERE kind = ? AND day >= ? AND day <= ?".to_string();
    let mut values: Vec<Val> = vec![
        search.kind.into(),
        search.span_from.into(),
        search.span_to.into(),
    ];
    if !search.categories.is_empty() {
        let each = vec!["category = ? OR category LIKE ? || '.%'"; search.categories.len()];
        filter.push_str(&format!(" AND ({})", each.join(" OR ")));
        for slug in &search.categories {
            values.extend([slug.as_str().into(), slug.as_str().into()]);
        }
    }
    if !search.merchant.is_empty() {
        filter.push_str(" AND merchant LIKE ? ESCAPE '\\'");
        values.push(contains(&search.merchant).into());
    }
    // money in is stored negative, but an answer about income should read as positive
    let sign = if search.kind == "income" { -1 } else { 1 };
    let sql = format!("SELECT day, amount FROM ledger {filter} ORDER BY day");
    let (mut total, mut count, mut months) = (0, 0, Vec::<(String, i64)>::new());
    for row in db.rows(&sql, &values)? {
        let (name, amount) = (month_name(row.int(0)), sign * row.int(1));
        total += amount;
        count += 1;
        match months.last_mut() {
            Some((last, sum)) if *last == name => *sum += amount,
            _ => months.push((name, amount)),
        }
    }
    let sql = format!("{LINE} {filter} ORDER BY ABS(amount) DESC, day DESC LIMIT 10");
    let lines: Vec<Json> = db
        .rows(&sql, &values)?
        .iter()
        .map(|row| line(row, own))
        .collect();
    let names = search.categories.iter().map(|slug| {
        let group = GROUPS.iter().find(|group| group.slug == slug);
        Json::from(group.map_or_else(|| own.label(slug), |group| group.name.to_string()))
    });
    let months = months
        .into_iter()
        .map(|(month, total)| obj([("month", month.into()), ("total", total.into())]));
    Ok(obj([
        ("kind", search.kind.into()),
        ("categories", names.collect::<Vec<Json>>().into()),
        ("merchant", search.merchant.as_str().into()),
        ("from", format(search.span_from).into()),
        ("to", format(search.span_to).into()),
        ("total", total.into()),
        ("count", count.into()),
        ("months", months.collect::<Vec<Json>>().into()),
        ("lines", lines.into()),
    ]))
}

/// a pattern matching text anywhere, with its symbols taken literally.
fn contains(text: &str) -> String {
    let plain = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{plain}%")
}

/// one line of activity as json.
fn line(row: &Row, names: &Names) -> Json {
    let category = row.text(6);
    obj([
        ("id", row.text(0).into()),
        ("date", format(row.int(1)).into()),
        ("merchant", row.text(2).into()),
        ("account", row.text(3).into()),
        ("amount", row.int(4).into()),
        ("pending", (row.int(5) == 1).into()),
        ("label", names.label(&category).into()),
        ("category", category.into()),
        ("kind", row.text(7).into()),
        ("other_account", row.opt_text(8).into()),
        ("currency", row.text(9).into()),
        ("guessed", (row.int(10) == 1).into()),
    ])
}

/// the columns `line` reads. the last two name the far side of a matched transfer.
const LINE: &str = "SELECT id, day, merchant, account, amount, pending, category, kind,
    (SELECT f.name FROM transfers x
        JOIN transactions t ON t.id = CASE WHEN x.out_id = l.id THEN x.in_id ELSE x.out_id END
        JOIN accounts f ON f.id = t.account_id
        WHERE x.status = 'matched' AND (x.out_id = l.id OR x.in_id = l.id)) AS far, currency, guessed
    FROM ledger l";

/// activity for a month, filtered by text, account or group.
pub fn activity(db: &Db, request: &Request, today: Day) -> Result<Json, String> {
    let from = chosen_month(request, today);
    let text = request.param("q").map(contains);
    let mut offset = request
        .param("offset")
        .and_then(|o| o.parse::<i64>().ok())
        .unwrap_or(0);
    offset = offset.clamp(0, 1_000_000);
    // a search looks through all history, since you rarely know the month
    let filter = "WHERE (?1 IS NOT NULL OR (day >= ?2 AND day < ?3))
        AND (?1 IS NULL OR merchant LIKE ?1 ESCAPE '\\')
        AND (?4 IS NULL OR account_id = ?4)
        AND (?5 IS NULL OR (kind = 'spend' AND (category = ?5 OR category LIKE ?5 || '.%')))";
    let mut values: Vec<Val> = vec![
        text.into(),
        from.into(),
        month_start(from, 1).into(),
        request.param("account").into(),
        request.param("group").into(),
    ];
    let spent =
        format!("SELECT SUM(CASE WHEN kind = 'spend' THEN amount END) FROM ledger {filter}");
    let spent = number(db, &spent, &values)?;
    let sql = format!("{LINE} {filter} ORDER BY day DESC, id LIMIT ?6 OFFSET ?7");
    // one extra row tells us whether there is another page
    values.extend([(PAGE + 1).into(), offset.into()]);
    let mut rows = db.rows(&sql, &values)?;
    let more = rows.len() as i64 > PAGE;
    rows.truncate(PAGE as usize);
    let names = Names::load(db)?;
    let lines = rows.iter().map(|row| line(row, &names));
    Ok(obj([
        ("month", month_name(from).into()),
        ("spent", spent.into()),
        ("more", more.into()),
        ("lines", lines.collect::<Vec<Json>>().into()),
    ]))
}

/// accounts under their banks.
pub fn accounts(db: &Db) -> Result<Json, String> {
    let sql = "SELECT id, item_id, name, mask, type, subtype, balance, currency
        FROM accounts WHERE id NOT IN (SELECT account_id FROM loans) ORDER BY type, name";
    let accounts = db.rows(sql, &[])?.into_iter().map(|row| {
        obj([
            ("id", row.text(0).into()),
            ("bank", row.text(1).into()),
            ("name", row.text(2).into()),
            ("mask", row.text(3).into()),
            ("type", row.text(4).into()),
            ("subtype", row.text(5).into()),
            ("balance", row.opt_int(6).into()),
            ("currency", row.text(7).into()),
        ])
    });
    Ok(obj([
        ("banks", banks(db)?),
        ("accounts", accounts.collect::<Vec<Json>>().into()),
    ]))
}

/// the groups and subcategories to choose from. `own` is set on the ones you added.
pub fn categories(db: &Db) -> Result<Json, String> {
    let names = Names::load(db)?;
    let groups = GROUPS.iter().map(|group| {
        let subs = group.subs.iter().map(|(sub, name)| {
            let slug = format!("{}.{sub}", group.slug);
            obj([
                ("slug", slug.into()),
                ("name", (*name).into()),
                ("own", Json::Null),
            ])
        });
        let added = names.all().iter().filter(|own| own.group == group.slug);
        let added = added.map(|own| {
            obj([
                ("slug", own.slug.as_str().into()),
                ("name", own.name.as_str().into()),
                ("own", own.id.into()),
            ])
        });
        obj([
            ("slug", group.slug.into()),
            ("name", group.name.into()),
            ("subs", subs.chain(added).collect::<Vec<Json>>().into()),
        ])
    });
    Ok(groups.collect::<Vec<Json>>().into())
}

/// quotes a csv field. a leading = + - @ would run as a formula in a spreadsheet,
/// and merchant names come from strangers.
fn csv_field(text: &str) -> String {
    let risky = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    format!(
        "\"{}{}\"",
        if risky { "'" } else { "" },
        text.replace('"', "\"\"")
    )
}

/// every transaction from every account in one csv file.
pub fn csv(db: &Db) -> Result<String, String> {
    let mut out =
        String::from("date,merchant,account,amount,currency,category,counts_as,moved_with\n");
    let names = Names::load(db)?;
    for row in db.rows(&format!("{LINE} ORDER BY day DESC, id"), &[])? {
        let amount = row.int(4);
        let sign = if amount < 0 { "-" } else { "" };
        let fields = [
            format(row.int(1)),
            csv_field(&row.text(2)),
            csv_field(&row.text(3)),
            format!("{sign}{}.{:02}", amount.abs() / 100, amount.abs() % 100),
            csv_field(&row.text(9)),
            csv_field(&names.exported(&row.text(6))),
            row.text(7),
            csv_field(&row.text(8)),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn csv_cannot_smuggle_formulas() {
        assert_eq!(csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field("Joe's, \"Bar\""), "\"Joe's, \"\"Bar\"\"\"");
    }
}
