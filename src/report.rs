//! read-only questions the pages ask of the ledger.

use crate::categories::{
    GROUPS, INCOME, MOVE, NOT_SPENDING, TO_SAVINGS, UNCATEGORIZED, doubtful_move, is_move,
    is_within,
};
use crate::date::{Day, format, month_start, parse, to_ymd};
use crate::held::{self, Size};
use crate::sqlite::{Db, Row, Val};
use std::collections::HashMap;
use crate::transfers::MAX_GAP;
use crate::json::{Json, obj};
use crate::http::Request;
use crate::worth::kind_of;
use crate::own::{self, Names};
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
    let named = names.spending().into_iter();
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

/// money in, split over the groups you added for it. what is in none of them comes first.
fn earned(db: &Db, from: Day, to: Day) -> Result<Json, String> {
    let sql = "SELECT category, -SUM(amount) FROM ledger
        WHERE kind = 'income' AND day >= ? AND day < ? GROUP BY category";
    let rows = db.rows(sql, &[from.into(), to.into()])?;
    let names = Names::load(db)?;
    let heads = || names.heads().iter().filter(|head| head.is_income);
    let sum = |wanted: &dyn Fn(&str) -> bool| -> i64 {
        let inside = rows.iter().filter(|row| wanted(&row.text(0)));
        inside.map(|row| row.int(1)).sum()
    };
    let rest = sum(&|slug| !heads().any(|head| is_within(slug, &head.slug)));
    let parts = heads().map(|head| {
        let total = sum(&|slug| is_within(slug, &head.slug));
        (head.name.as_str(), head.slug.as_str(), total)
    });
    let all = [("Income", INCOME, rest)].into_iter().chain(parts);
    let list = all.filter(|(_, _, total)| *total != 0);
    let list = list.map(|(name, slug, total)| {
        obj([
            ("name", name.into()),
            ("slug", slug.into()),
            ("total", total.into()),
        ])
    });
    Ok(list.collect::<Vec<Json>>().into())
}

/// what went into each savings account from outside them, less what came back out. read from the
/// savings side only, so a transfer with both halves here counts once. income that lands there,
/// like part of a paycheck, is set aside as well as earned.
fn set_aside(db: &Db, from: Day, to: Day) -> Result<Json, String> {
    // moving money between two savings accounts sets nothing more aside
    let sql = "SELECT account_id, account, mask, -SUM(amount) FROM ledger l
        WHERE kind IN ('move', 'income') AND day >= ? AND day < ? AND account_id IN (SELECT id FROM savers)
            AND NOT EXISTS (SELECT 1 FROM transfers x
                JOIN transactions t ON t.id = CASE WHEN x.out_id = l.id THEN x.in_id ELSE x.out_id END
                WHERE x.status = 'matched' AND (x.out_id = l.id OR x.in_id = l.id)
                    AND t.account_id IN (SELECT id FROM savers))
        GROUP BY account_id HAVING SUM(amount) <> 0 ORDER BY 4 DESC, account_id";
    let list = db.rows(sql, &[from.into(), to.into()])?.into_iter();
    let list = list.map(|row| {
        obj([
            ("name", row.text(1).into()),
            ("mask", row.text(2).into()),
            ("total", row.int(3).into()),
        ])
    });
    let mut list: Vec<Json> = list.collect();
    // what you filed as savings, at a bank that isn't connected. left out when a savings account
    // here has the other half and it only hasn't been matched yet, or it would count twice. the
    // case makes sqlite look at the category first, or it hunts for a half for every purchase
    let sql = "SELECT SUM(amount) FROM ledger l WHERE kind = 'move' AND day >= ?2
        AND day < ?3 AND NOT matched AND account_type IN ('depository', 'credit')
        AND account_id NOT IN (SELECT id FROM savers)
        AND CASE WHEN category = ?1 THEN NOT EXISTS (SELECT 1 FROM ledger s WHERE s.day BETWEEN l.day - ?4 AND l.day + ?4
            AND s.amount = -l.amount AND NOT s.matched AND s.account_id IN (SELECT id FROM savers)) ELSE 0 END";
    let values = [TO_SAVINGS.into(), from.into(), to.into(), MAX_GAP.into()];
    let elsewhere = number(db, sql, &values)?;
    if elsewhere != 0 {
        list.push(obj([
            ("name", "Other savings".into()),
            ("mask", "".into()),
            ("total", elsewhere.into()),
        ]));
    }
    Ok(list.into())
}

/// money that arrived in cash accounts and isn't income, because nobody has said what it is. the
/// flow picture mentions it, or a month could look overspent with no reason given.
pub fn unsorted_in(db: &Db, from: Day, to: Day) -> Result<i64, String> {
    let sql = "SELECT -SUM(amount) FROM ledger WHERE amount < 0 AND day >= ? AND day < ?
        AND NOT decided AND NOT matched AND currency = 'USD' AND account_type = 'depository'
        AND category IN ('move', 'uncategorized')";
    number(db, sql, &[from.into(), to.into()])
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
        ("earned", earned(db, from, to)?),
        ("set_aside", set_aside(db, from, to)?),
        ("unsorted_in", unsorted_in(db, from, to)?.into()),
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

/// every account's name, last digits and bank, read once per request.
struct Places(HashMap<String, [String; 3]>);

impl Places {
    fn load(db: &Db) -> Result<Places, String> {
        let sql =
            "SELECT a.id, a.name, a.mask, i.name FROM accounts a JOIN items i ON i.id = a.item_id";
        let rows = db.rows(sql, &[])?;
        let list = rows
            .iter()
            .map(|row| (row.text(0), [row.text(1), row.text(2), row.text(3)]));
        Ok(Places(list.collect()))
    }

    /// one end of a transfer, or null when it isn't known.
    fn get(&self, id: &str) -> Json {
        self.0.get(id).map_or(Json::Null, |[name, mask, bank]| {
            obj([
                ("name", name.as_str().into()),
                ("mask", mask.as_str().into()),
                ("bank", bank.as_str().into()),
            ])
        })
    }

    /// the account's name alone.
    fn name(&self, id: &str) -> &str {
        self.0.get(id).map_or("", |[name, ..]| name)
    }
}

/// things only a person can decide.
fn review(db: &Db, today: Day) -> Result<Json, String> {
    let mut list = Vec::new();
    let places = Places::load(db)?;
    let suggested =
        "SELECT o.id, i.id, o.account_id, i.account_id, o.amount, o.day, o.merchant, i.day
        FROM transfers x JOIN ledger o ON o.id = x.out_id JOIN ledger i ON i.id = x.in_id
        WHERE x.status = 'suggested' AND o.posted >= ? ORDER BY o.day DESC";
    for row in db.rows(suggested, &[(today - REVIEW_DAYS).into()])? {
        list.push(obj([
            ("type", "transfer".into()),
            ("out_id", row.text(0).into()),
            ("in_id", row.text(1).into()),
            ("from", places.get(&row.text(2))),
            ("to", places.get(&row.text(3))),
            ("amount", row.int(4).into()),
            ("date", format(row.int(5)).into()),
            ("merchant", row.text(6).into()),
            ("arrived", format(row.int(7)).into()),
        ]));
    }
    let undecided = "SELECT id, merchant, account, amount, day, posted, category, plaid_category,
            mask, kind, (SELECT i.name FROM items i JOIN accounts a ON a.item_id = i.id
                WHERE a.id = l.account_id), account_id IN (SELECT id FROM savers)
        FROM ledger l WHERE NOT decided AND NOT matched AND NOT pending AND posted >= ?
            AND account_type IN ('depository', 'credit') AND category IN ('move', 'uncategorized')
            AND NOT EXISTS (SELECT 1 FROM transfers x WHERE x.status = 'suggested'
                AND (x.out_id = l.id OR x.in_id = l.id))
        ORDER BY day DESC";
    for row in db.rows(undecided, &[(today - REVIEW_DAYS).into()])? {
        let is_move = row.text(6) == "move";
        // give the other half a few days to show up before asking
        let waiting = today - row.int(5) <= MAX_GAP;
        // some banks call zelle a plain account transfer, but it usually comes from a person
        let is_zelle = row.text(1).to_lowercase().contains("zelle");
        let bank_says = doubtful_move(&row.text(7)).or(is_zelle.then_some("a transfer"));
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
            ("saves", (row.int(11) == 1).into()),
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
    let places = Places::load(db)?;
    let lines: Vec<Json> = db
        .rows(&sql, &values)?
        .iter()
        .map(|row| line(row, own, &places))
        .collect();
    let names = search.categories.iter();
    let names = names.map(|slug| Json::from(own.title(slug)));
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
fn line(row: &Row, names: &Names, places: &Places) -> Json {
    let category = row.text(6);
    // where moved money came from and went. a side nobody matched stays null
    let (mut from, mut to) = (Json::Null, Json::Null);
    if is_move(&category) {
        (from, to) = (places.get(&row.text(12)), places.get(&row.text(8)));
        if row.int(4) < 0 {
            (from, to) = (to, from);
        }
    }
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
        ("from", from),
        ("to", to),
        ("currency", row.text(9).into()),
        ("guessed", (row.int(10) == 1).into()),
        ("saves", (row.int(11) == 1).into()),
    ])
}

/// the columns `line` reads. `far` is the account on the other side of a match.
const LINE: &str = "SELECT id, day, merchant, account, amount, pending, category, kind,
    (SELECT t.account_id FROM transfers x
        JOIN transactions t ON t.id = CASE WHEN x.out_id = l.id THEN x.in_id ELSE x.out_id END
        WHERE x.status = 'matched' AND (x.out_id = l.id OR x.in_id = l.id)) AS far, currency, guessed,
    account_id IN (SELECT id FROM savers) AS saves, account_id
    FROM ledger l";

/// the order for a sort named in the address. only these reach the sql, never the text itself.
fn order(name: Option<&str>) -> &'static str {
    match name {
        Some("oldest") => "day, id",
        // by size, since money in is stored negative
        Some("largest") => "ABS(amount) DESC, day DESC, id",
        Some("smallest") => "ABS(amount), day DESC, id",
        Some("name") => "merchant COLLATE NOCASE, day DESC, id",
        _ => "day DESC, id",
    }
}

/// activity for a month, or for the dates asked for, filtered by text, account, group, category and
/// amount. a matched transfer is one line, not two.
pub fn activity(db: &Db, request: &Request, today: Day) -> Result<Json, String> {
    let from = chosen_month(request, today);
    let text = request.param("q").map(contains);
    let mut offset = request
        .param("offset")
        .and_then(|o| o.parse::<i64>().ok())
        .unwrap_or(0);
    offset = offset.clamp(0, 1_000_000);
    // chosen dates replace the month, and either end can stay open. a search without them looks
    // through all history, since you rarely know the month
    let since = request.param("from").and_then(parse);
    let until = request.param("to").and_then(parse).map(|day| day + 1);
    let (first, end) = if text.is_some() || since.is_some() || until.is_some() {
        (since.unwrap_or(Day::MIN), until.unwrap_or(Day::MAX))
    } else {
        (from, month_start(from, 1))
    };
    let cents = |name: &str| Json::parse(request.param(name)?).ok()?.cents();
    let fits = |t: &str| {
        format!(
            "{t}.day >= ?2 AND {t}.day < ?3
            AND (?1 IS NULL OR {t}.merchant LIKE ?1 ESCAPE '\\')
            AND (?4 IS NULL OR {t}.account_id = ?4)
            AND (?5 IS NULL OR (?5 IN ('income', 'move') AND {t}.kind = ?5)
                OR ({t}.kind IN ('spend', 'income') AND ({t}.category = ?5 OR {t}.category LIKE ?5 || '.%')))
            AND (?6 IS NULL OR {t}.category = ?6)
            AND (?7 IS NULL OR ABS({t}.amount) >= ?7)
            AND (?8 IS NULL OR ABS({t}.amount) <= ?8)"
        )
    };
    let filter = format!("WHERE {}", fits("l"));
    let mut values: Vec<Val> = vec![
        text.into(),
        first.into(),
        end.into(),
        request.param("account").into(),
        request.param("group").into(),
        request.param("category").into(),
        cents("min").into(),
        cents("max").into(),
    ];
    let sums = format!(
        "SELECT SUM(CASE WHEN kind = 'spend' THEN amount END),
            -SUM(CASE WHEN kind = 'income' THEN amount END) FROM ledger l {filter}"
    );
    let sums = db.rows(&sums, &values)?;
    let (spent, income) = sums.first().map_or((0, 0), |row| (row.int(0), row.int(1)));
    // half of a transfer steps aside only when the other half is listed too, so a search or an
    // account that finds one half still shows it. the half you filed speaks for both, then the one
    // with the more exact name, then the one the money left
    let rank =
        |t: &str| format!("{t}.decided * 4 + ({t}.category <> '{MOVE}') * 2 + ({t}.amount > 0)");
    let other = format!(
        "SELECT 1 FROM transfers x JOIN ledger o
            ON o.id = CASE WHEN x.out_id = l.id THEN x.in_id ELSE x.out_id END
        WHERE x.status = 'matched' AND (x.out_id = l.id OR x.in_id = l.id)
            AND {} > {} AND {}",
        rank("o"),
        rank("l"),
        fits("o")
    );
    let sql = format!(
        "{LINE} {filter} AND NOT (l.matched AND EXISTS ({other}))
        ORDER BY {} LIMIT ?9 OFFSET ?10",
        order(request.param("sort"))
    );
    // one extra row tells us whether there is another page
    values.extend([(PAGE + 1).into(), offset.into()]);
    let mut rows = db.rows(&sql, &values)?;
    let more = rows.len() as i64 > PAGE;
    rows.truncate(PAGE as usize);
    let names = Names::load(db)?;
    let places = Places::load(db)?;
    let lines = rows.iter().map(|row| line(row, &names, &places));
    Ok(obj([
        ("month", month_name(from).into()),
        ("spent", spent.into()),
        ("income", income.into()),
        ("more", more.into()),
        ("lines", lines.collect::<Vec<Json>>().into()),
    ]))
}

/// accounts under their banks.
pub fn accounts(db: &Db, today: Day) -> Result<Json, String> {
    let sql = "SELECT a.id, a.item_id, a.name, a.mask, a.type, a.subtype, a.balance, a.currency,
            a.own_subtype, h.as_of, h.balance
        FROM accounts a LEFT JOIN held h ON h.account_id = a.id
        WHERE a.id NOT IN (SELECT account_id FROM loans) ORDER BY a.type, a.name";
    let mut accounts = Vec::new();
    for row in db.rows(sql, &[])? {
        let mut monthly = Vec::new();
        for one in held::monthly(db, &row.text(0))? {
            // with a rate, the amount is what it came to last time
            let amount = one.latest(db, &row.text(0), today)?;
            let (rate, of) = match one.size {
                Size::Set(_) => (None, None),
                Size::Yearly(rate) => (Some(rate), None),
                Size::Of(account, rate) => (Some(rate), Some(account)),
            };
            monthly.push(obj([
                ("name", one.name.into()),
                ("amount", amount.into()),
                ("day", one.day.into()),
                ("rate", rate.into()),
                ("of", of.into()),
            ]));
        }
        accounts.push(obj([
            ("id", row.text(0).into()),
            ("bank", row.text(1).into()),
            ("name", row.text(2).into()),
            ("mask", row.text(3).into()),
            ("type", row.text(4).into()),
            ("subtype", row.text(5).into()),
            ("balance", row.opt_int(6).into()),
            ("currency", row.text(7).into()),
            ("own_subtype", row.opt_text(8).into()),
            // where it goes when you choose nothing
            (
                "kind",
                kind_of(&row.text(4), &row.text(5), &row.text(2)).into(),
            ),
            // only for one entered by hand: the newest balance typed, and what changes it monthly
            ("as_of", row.opt_int(9).map(format).into()),
            ("entered", row.opt_int(10).into()),
            ("monthly", monthly.into()),
        ]));
    }
    Ok(obj([("banks", banks(db)?), ("accounts", accounts.into())]))
}

/// the categories to choose from, under their groups: the built-in ones, then yours. an icon or a
/// colour is there only when you chose one.
pub fn categories(db: &Db) -> Result<Json, String> {
    let (names, looks) = (Names::load(db)?, own::looks(db)?);
    let look = |slug: &str| looks.get(slug).cloned().unwrap_or_default();
    let entry = |slug: &str, name: &str, own: Json| {
        let (icon, _) = look(slug);
        obj([
            ("slug", slug.into()),
            ("name", name.into()),
            ("own", own),
            ("icon", icon.into()),
        ])
    };
    let group = |slug: &str, name: &str, own: Json, spending: bool, first: Vec<Json>| {
        let added = names.all().iter().filter(|own| own.group == slug);
        let added = added.map(|own| entry(&own.slug, &own.name, own.id.into()));
        let subs: Vec<Json> = first.into_iter().chain(added).collect();
        let (icon, color) = look(slug);
        obj([
            ("slug", slug.into()),
            ("name", name.into()),
            ("own", own),
            ("icon", icon.into()),
            ("color", color.into()),
            ("spending", spending.into()),
            ("subs", subs.into()),
        ])
    };
    let mut list = Vec::new();
    for g in GROUPS {
        let subs = g.subs.iter();
        let subs = subs.map(|(sub, name)| entry(&format!("{}.{sub}", g.slug), name, Json::Null));
        list.push(group(g.slug, g.name, Json::Null, true, subs.collect()));
    }
    let group = &group;
    let heads = |is_income: bool| {
        let mine = names.heads().iter();
        let mine = mine.filter(move |head| head.is_income == is_income);
        mine.map(move |head| {
            // something can be filed right under the group, so it is its own first category
            let first = entry(&head.slug, &head.name, Json::Null);
            group(
                &head.slug,
                &head.name,
                head.id.into(),
                !is_income,
                vec![first],
            )
        })
    };
    list.extend(heads(false));
    for (slug, name, subs) in NOT_SPENDING {
        let subs = subs.iter().map(|(sub, name)| entry(sub, name, Json::Null));
        list.push(group(slug, name, Json::Null, false, subs.collect()));
    }
    list.extend(heads(true));
    Ok(list.into())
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
    let (names, places) = (Names::load(db)?, Places::load(db)?);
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
            csv_field(places.name(&row.text(8))),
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
