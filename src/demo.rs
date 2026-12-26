//! made-up banks and purchases for trying the app. saved the same way as plaid's data, so
//! the real sorting, matching and totals run on it.

use crate::date::{Day, format, local_now, month_start, parse, to_ymd, unix_now};
use crate::plaid::{Changes, PlaidError};
use crate::json::{Json, obj};
use crate::plan::set_limit;
use crate::crypto::seal;
use crate::sync::App;

/// the everyday bank, with a checking account and a card
const MAIN: &str = "demo-main";
/// a bank that wants a new sign-in, so that state can be seen too
const STALE: &str = "demo-stale";
/// how long ago the second bank stopped answering
const STALE_DAYS: Day = 8;
const MONTHS: i64 = 6;

/// (account, bank, name, last digits, type, subtype, cents)
type Account = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i64,
);
const ACCOUNTS: [Account; 3] = [
    (
        "demo-checking",
        MAIN,
        "Everyday Checking",
        "4821",
        "depository",
        "checking",
        421_237,
    ),
    (
        "demo-card",
        MAIN,
        "Rewards Card",
        "9034",
        "credit",
        "credit card",
        61_842,
    ),
    (
        "demo-savings",
        STALE,
        "Rainy Day Savings",
        "7710",
        "depository",
        "savings",
        930_000,
    ),
];

const RESTAURANTS: [&str; 4] = [
    "Noodle Harbor",
    "Taco Lantern",
    "The Copper Spoon",
    "Slice Theory",
];
const SHOPS: [(&str, &str, i64); 5] = [
    ("Pixel & Post", "GENERAL_MERCHANDISE_ELECTRONICS", 7_999),
    (
        "Thread Theory",
        "GENERAL_MERCHANDISE_CLOTHING_AND_ACCESSORIES",
        5_400,
    ),
    (
        "Paper Lantern Books",
        "GENERAL_MERCHANDISE_BOOKSTORES_AND_NEWSSTANDS",
        2_250,
    ),
    ("Nail & Timber", "HOME_IMPROVEMENT_HARDWARE", 3_118),
    (
        "Corner Remedies",
        "MEDICAL_PHARMACIES_AND_SUPPLEMENTS",
        1_425,
    ),
];

/// a number that looks random but is the same for the same day every time.
fn scramble(day: Day, salt: i64) -> i64 {
    let mixed = (day as u64 ^ (salt as u64) << 32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((mixed ^ mixed >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 33) as i64
}

/// cents the way plaid writes money.
fn dollars(cents: i64) -> Json {
    let sign = if cents < 0 { "-" } else { "" };
    Json::Num(format!(
        "{sign}{}.{:02}",
        cents.abs() / 100,
        cents.abs() % 100
    ))
}

/// one transaction the way plaid sends it. positive amounts are money out.
fn entry(id: &str, account: &str, day: Day, cents: i64, name: &str, category: &str) -> Json {
    let confidence = if category == "OTHER_OTHER" {
        "LOW"
    } else {
        "VERY_HIGH"
    };
    obj([
        ("transaction_id", id.into()),
        ("account_id", account.into()),
        ("amount", dollars(cents)),
        ("date", format(day).into()),
        ("merchant_name", name.into()),
        ("iso_currency_code", "USD".into()),
        (
            "personal_finance_category",
            obj([
                ("detailed", category.into()),
                ("confidence_level", confidence.into()),
            ]),
        ),
    ])
}

/// adds a field to a transaction.
fn with(mut entry: Json, name: &str, value: Json) -> Json {
    if let Json::Obj(fields) = &mut entry {
        fields.push((name.to_string(), value));
    }
    entry
}

/// what happened at the everyday bank on one day.
fn main_day(day: Day, today: Day) -> Vec<Json> {
    let date = to_ymd(day).2;
    // 1970-01-01 was a thursday, and 0 is sunday
    let weekday = (day + 4).rem_euclid(7);
    let mut made = Vec::new();
    let mut add = |account: &str, cents: i64, name: &str, category: &str| {
        let id = format!("demo-{day}-{}", made.len());
        made.push(entry(&id, account, day, cents, name, category));
    };
    let (bank, card) = ("demo-checking", "demo-card");
    match date {
        1 => add(
            bank,
            165_000,
            "Willow Court Apartments",
            "RENT_AND_UTILITIES_RENT",
        ),
        3 => add(
            bank,
            30_000,
            "Transfer to Savings",
            "TRANSFER_OUT_ACCOUNT_TRANSFER",
        ),
        5 => add(
            bank,
            5_999,
            "Brightwire Internet",
            "RENT_AND_UTILITIES_INTERNET_AND_CABLE",
        ),
        7 => add(card, 1_549, "Lantern TV", "ENTERTAINMENT_TV_AND_MOVIES"),
        8 => {
            let bill = 5_800 + scramble(day, 1) % 4_000;
            add(
                bank,
                bill,
                "Tri-County Electric",
                "RENT_AND_UTILITIES_GAS_AND_ELECTRICITY",
            );
        }
        12 => add(bank, 4_500, "Pebble Mobile", "RENT_AND_UTILITIES_TELEPHONE"),
        14 => add(
            card,
            3_500,
            "Granite Gym",
            "PERSONAL_CARE_GYMS_AND_FITNESS_CENTERS",
        ),
        // the two sides of a card payment land a day apart
        18 | 19 => {
            let payment = 88_000 + scramble(month_start(day, 0), 2) % 15_000;
            let kind = "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT";
            if date == 18 {
                add(bank, payment, "Rewards Card Payment", kind);
            } else {
                add(card, -payment, "Payment Received", kind);
            }
        }
        _ => {}
    }
    if weekday == 5 && (day / 7) % 2 == 0 {
        add(bank, -218_460, "Maple & Finch Payroll", "INCOME_WAGES");
    }
    if weekday == 3 || weekday == 6 {
        let cost = 4_200 + scramble(day, 3) % 5_300;
        add(card, cost, "Green Fork Market", "FOOD_AND_DRINK_GROCERIES");
    }
    if weekday == 1 && scramble(day, 4) % 2 == 0 {
        add(
            card,
            3_100 + scramble(day, 5) % 1_400,
            "Roadrunner Fuel",
            "TRANSPORTATION_GAS",
        );
    }
    if scramble(day, 6) % 4 == 0 {
        let place = RESTAURANTS[(scramble(day, 7) % 4) as usize];
        add(
            card,
            1_400 + scramble(day, 8) % 3_200,
            place,
            "FOOD_AND_DRINK_RESTAURANT",
        );
    }
    if scramble(day, 9) % 9 == 0 {
        let (shop, category, cost) = SHOPS[(scramble(day, 10) % 5) as usize];
        add(card, cost, shop, category);
    }
    if scramble(day, 11) % 13 == 0 {
        add(
            card,
            1_800 + scramble(day, 12) % 2_000,
            "SQ *BLUE DOOR",
            "OTHER_OTHER",
        );
    }
    // a coffee most days. today's is still pending, and settles under a new id tomorrow
    if day == today || (1..=5).contains(&weekday) {
        let (waiting, settled) = (format!("demo-{day}-pending"), format!("demo-{day}-coffee"));
        let cost = 425 + scramble(day, 13) % 275;
        let coffee = |id: &str| {
            entry(
                id,
                card,
                day,
                cost,
                "Kettle & Crow",
                "FOOD_AND_DRINK_COFFEE",
            )
        };
        made.push(if day == today {
            with(coffee(&waiting), "pending", true.into())
        } else {
            with(coffee(&settled), "pending_transaction_id", waiting.into())
        });
    }
    made
}

/// what happened at the bank that stopped answering.
fn stale_day(day: Day) -> Vec<Json> {
    let one = |cents, name, kind| {
        let id = format!("demo-s-{day}");
        vec![entry(&id, "demo-savings", day, cents, name, kind)]
    };
    match to_ymd(day).2 {
        4 => one(
            -30_000,
            "Transfer from Checking",
            "TRANSFER_IN_ACCOUNT_TRANSFER",
        ),
        28 => one(-1_940, "Interest", "INCOME_INTEREST_EARNED"),
        _ => Vec::new(),
    }
}

/// a few things that need a decision, placed close enough to today to be seen.
fn oddities(item: &str, today: Day) -> Vec<Json> {
    if item == STALE {
        // only one side looks like a transfer, so the app has to ask
        let id = "demo-odd-in";
        return vec![entry(
            id,
            "demo-savings",
            today - 10,
            -12_500,
            "Mobile Deposit",
            "OTHER_OTHER",
        )];
    }
    let clothes = "GENERAL_MERCHANDISE_CLOTHING_AND_ACCESSORIES";
    vec![
        entry(
            "demo-odd-out",
            "demo-checking",
            today - 9,
            12_500,
            "Online Transfer",
            "TRANSFER_OUT_ACCOUNT_TRANSFER",
        ),
        entry(
            "demo-odd-buy",
            "demo-card",
            today - 12,
            6_850,
            "Thread Theory",
            clothes,
        ),
        entry(
            "demo-odd-refund",
            "demo-card",
            today - 5,
            -6_850,
            "Thread Theory",
            clothes,
        ),
        entry(
            "demo-odd-lost",
            "demo-card",
            today - 2,
            2_730,
            "TST* 0417 MKT",
            "OTHER_OTHER",
        ),
    ]
}

/// everything since the last sync, and the bank's balances. the cursor is the last day made.
pub fn fetch(item: &str, cursor: &str, today: Day) -> Result<(Changes, Vec<Json>), PlaidError> {
    let last = parse(cursor);
    if item == STALE && last.is_some() {
        return Err(PlaidError {
            code: "ITEM_LOGIN_REQUIRED".into(),
            message: "the demo's second bank always wants a new sign-in".into(),
        });
    }
    let mut changes = Changes {
        cursor: format(today),
        complete: true,
        ..Changes::default()
    };
    if last.is_none() {
        changes.upserts = oddities(item, today);
    }
    // the last day is made again, because it wasn't over and its coffee was pending
    for day in last.unwrap_or(month_start(today, -MONTHS))..=today {
        if item == MAIN {
            changes.upserts.extend(main_day(day, today));
        } else if day <= today - STALE_DAYS {
            changes.upserts.extend(stale_day(day));
        }
    }
    let accounts = ACCOUNTS.iter().filter(|account| account.1 == item);
    let accounts = accounts.map(|(id, _, name, mask, kind, subtype, cents)| {
        obj([
            ("account_id", (*id).into()),
            ("name", (*name).into()),
            ("mask", (*mask).into()),
            ("type", (*kind).into()),
            ("subtype", (*subtype).into()),
            ("balances", obj([("current", dollars(*cents))])),
        ])
    });
    Ok((changes, accounts.collect()))
}

/// fills an empty demo database and turns on the fixed sign-in code.
pub fn prepare(app: &App) -> Result<(), String> {
    let new_login =
        "INSERT INTO authenticators VALUES ('demo', '', -1, 0, 0) ON CONFLICT DO NOTHING";
    app.db().run(new_login, &[])?;
    if !app.db().rows("SELECT 1 FROM items", &[])?.is_empty() {
        return Ok(());
    }
    let now = unix_now();
    for (id, name, at) in [
        (MAIN, "First Maple Bank (demo)", now),
        (STALE, "Old Elm Credit Union (demo)", now + 1),
    ] {
        let sealed = seal(&app.config.token_key, id, "demo")?;
        app.db().run(
            "INSERT INTO items (id, institution_id, name, token, created_at) VALUES (?, ?, ?, ?, ?)",
            &[id.into(), id.into(), name.into(), sealed.into(), at.into()],
        )?;
    }
    app.sync(None)?;
    let db = app.db();
    // one comfortable, one tight and one already passed, so each state can be seen
    for (group, limit) in [("home", 185_000), ("food", 90_000), ("shopping", 5_000)] {
        set_limit(&db, group, Some(limit))?;
    }
    let today = local_now().0;
    // balances are normally recorded night by night, so give the past some too
    for back in 0..MONTHS {
        for (id, _, _, _, kind, _, cents) in ACCOUNTS {
            let step = if kind == "credit" { -2_115 } else { 16_480 };
            db.run(
                "INSERT INTO balances VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
                &[
                    id.into(),
                    month_start(today, -back).into(),
                    (cents - step * (back + 1)).into(),
                ],
            )?;
        }
    }
    let sql = "UPDATE items SET status = 'needs_login', error = 'ITEM_LOGIN_REQUIRED' WHERE id = ?";
    db.run(sql, &[STALE.into()])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAIN, STALE, dollars, fetch};
    use std::collections::HashSet;
    use crate::date::parse;

    #[test]
    fn makes_the_same_data_every_time() {
        let today = parse("2026-12-26").expect("valid");
        let make = |cursor: &str| fetch(MAIN, cursor, today).expect("made").0;
        let first = make("");
        assert_eq!(first.upserts, make("").upserts);
        assert!(
            (150..600).contains(&first.upserts.len()),
            "{}",
            first.upserts.len()
        );
        let ids: HashSet<_> = first
            .upserts
            .iter()
            .map(|t| t.get("transaction_id").str())
            .collect();
        assert_eq!(ids.len(), first.upserts.len());
        let later = make("2026-12-25");
        assert!(later.upserts.len() < 15 && later.cursor == "2026-12-26");
        assert!(fetch(STALE, "", today).is_ok() && fetch(STALE, "2026-12-01", today).is_err());
    }

    #[test]
    fn writes_money_without_floats() {
        assert_eq!(dollars(-5).to_string(), "-0.05");
        assert_eq!(dollars(-5).cents(), Some(-5));
        assert_eq!(dollars(165_000).cents(), Some(165_000));
    }
}
