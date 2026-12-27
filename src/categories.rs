//! the spending groups, and how plaid's categories map onto them.

/// where the payments of a loan entered by hand go
pub const LOANS: &str = "bills.loans";
/// money moved between your own accounts. never counted as spending.
pub const MOVE: &str = "move";
/// more exact names for the same thing, to choose by hand. none of them is spending either.
pub const MOVES: Slugs = &[
    (MOVE, "Between my accounts"),
    (TO_SAVINGS, "To or from savings"),
    ("move.invest", "To or from investments"),
    ("move.card", "Card payment"),
];
/// money put into savings or taken out, also when that account isn't connected.
pub const TO_SAVINGS: &str = "move.savings";
/// money earned.
pub const INCOME: &str = "income";
/// plaid had no idea either.
pub const UNCATEGORIZED: &str = "uncategorized";

/// the group for whatever fits nowhere else.
pub const OTHER: &str = "other";

/// money that went to someone else. spending, unlike a move.
pub const TRANSFERS: &str = "transfers";

/// a top-level spending group with its (slug, name) subcategories.
pub struct Group {
    pub slug: &'static str,
    pub name: &'static str,
    pub subs: &'static [(&'static str, &'static str)],
}

/// edit this list to regroup. a category's full slug is `group.sub`.
pub const GROUPS: &[Group] = &[
    Group {
        slug: "home",
        name: "Home",
        subs: &[
            ("rent", "Rent and mortgage"),
            ("utilities", "Utilities"),
            ("internet", "Internet"),
            ("household", "Household"),
        ],
    },
    Group {
        slug: "food",
        name: "Food",
        subs: &[
            ("groceries", "Groceries"),
            ("out", "Eating out"),
            ("coffee", "Coffee"),
        ],
    },
    Group {
        slug: "transport",
        name: "Transport",
        subs: &[
            ("gas", "Gas"),
            ("car", "Car payment and repairs"),
            ("parking", "Parking and tolls"),
            ("rides", "Rides and transit"),
        ],
    },
    Group {
        slug: "shopping",
        name: "Shopping",
        subs: &[
            ("general", "General"),
            ("clothes", "Clothes"),
            ("tech", "Tech"),
            ("homelab", "Homelab"),
            ("gifts", "Gifts"),
            ("cash", "Cash withdrawals"),
        ],
    },
    Group {
        slug: "fun",
        name: "Fun",
        subs: &[
            ("games", "Games"),
            ("hobbies", "Hobbies"),
            ("out", "Going out"),
            ("travel", "Travel"),
        ],
    },
    Group {
        slug: "health",
        name: "Health",
        subs: &[
            ("doctor", "Doctor"),
            ("pharmacy", "Pharmacy"),
            ("fitness", "Fitness"),
            ("care", "Personal care"),
        ],
    },
    Group {
        slug: "bills",
        name: "Bills",
        subs: &[
            ("subscriptions", "Subscriptions"),
            ("phone", "Phone"),
            ("insurance", "Insurance"),
            ("loans", "Loans"),
            ("services", "Services"),
            ("fees", "Bank fees"),
            ("taxes", "Taxes"),
        ],
    },
    // plaid can't tell a friend from your own other account, so these are only filed by hand
    Group {
        slug: TRANSFERS,
        name: "Transfers",
        subs: &[
            ("people", "Sent to people"),
            ("family", "Family"),
            ("general", "Other transfers"),
        ],
    },
    // a home for categories you add that fit nowhere else
    Group {
        slug: OTHER,
        name: "Other",
        subs: &[("general", "Everything else")],
    },
];

/// full slugs with their names.
type Slugs = &'static [(&'static str, &'static str)];

/// the groups that aren't spending, as (slug, name, categories). you can add to these too, but they
/// have no limit and no place among the spending groups.
pub const NOT_SPENDING: &[(&str, &str, Slugs)] = &[
    (MOVE, "My own money moving", MOVES),
    (INCOME, "Money in", &[(INCOME, "Income")]),
];

/// the test, in sql, for a column holding any kind of move.
pub fn is_move_sql(column: &str) -> String {
    is_in_sql(column, MOVE)
}

/// the test, in sql, for a column holding any kind of income.
pub fn is_income_sql(column: &str) -> String {
    is_in_sql(column, INCOME)
}

fn is_in_sql(column: &str, group: &str) -> String {
    format!("({column} = '{group}' OR {column} LIKE '{group}.%')")
}

/// true for any kind of move between your own accounts, added ones included.
pub fn is_move(slug: &str) -> bool {
    slug.split('.').next() == Some(MOVE)
}

/// true for any kind of income, added ones included.
pub fn is_income(slug: &str) -> bool {
    slug.split('.').next() == Some(INCOME)
}

/// true when a category is this group or category, or sits inside it.
pub fn is_within(slug: &str, outer: &str) -> bool {
    let rest = slug.strip_prefix(outer);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// true for a slug the app knows, so nothing else can be stored.
pub fn is_known(slug: &str) -> bool {
    let is_move = MOVES.iter().any(|(known, _)| *known == slug);
    if is_move || [INCOME, UNCATEGORIZED].contains(&slug) {
        return true;
    }
    slug.split_once('.').is_some_and(|(group, sub)| {
        GROUPS
            .iter()
            .any(|g| g.slug == group && g.subs.iter().any(|(s, _)| *s == sub))
    })
}

/// the label shown for a category slug.
pub fn label(slug: &str) -> &'static str {
    match slug {
        MOVE => return "Moved",
        INCOME => return "Income",
        _ => {}
    }
    if let Some((_, name)) = MOVES.iter().find(|(known, _)| *known == slug) {
        return name;
    }
    slug.split_once('.')
        .and_then(|(group, sub)| {
            let group = GROUPS.iter().find(|g| g.slug == group)?;
            group
                .subs
                .iter()
                .find(|(s, _)| *s == sub)
                .map(|(_, name)| *name)
        })
        .unwrap_or("Uncategorized")
}

/// maps plaid's detailed category to ours. exact names first, then whole families,
/// so a category plaid adds later still lands somewhere sensible.
pub fn from_plaid(detailed: &str) -> &'static str {
    match detailed {
        // cash is gone once withdrawn, so it counts as spent
        "TRANSFER_OUT_WITHDRAWAL" => "shopping.cash",
        "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT" => MOVE,
        "LOAN_PAYMENTS_MORTGAGE_PAYMENT" | "RENT_AND_UTILITIES_RENT" => "home.rent",
        "LOAN_PAYMENTS_CAR_PAYMENT" | "GENERAL_SERVICES_AUTOMOTIVE" => "transport.car",
        "RENT_AND_UTILITIES_INTERNET_AND_CABLE" => "home.internet",
        "RENT_AND_UTILITIES_TELEPHONE" => "bills.phone",
        "FOOD_AND_DRINK_GROCERIES" => "food.groceries",
        "FOOD_AND_DRINK_COFFEE" => "food.coffee",
        "TRANSPORTATION_GAS" => "transport.gas",
        "TRANSPORTATION_PARKING" | "TRANSPORTATION_TOLLS" => "transport.parking",
        "GENERAL_MERCHANDISE_CLOTHING_AND_ACCESSORIES" => "shopping.clothes",
        "GENERAL_MERCHANDISE_ELECTRONICS" => "shopping.tech",
        "GENERAL_MERCHANDISE_GIFTS_AND_NOVELTIES" => "shopping.gifts",
        "GOVERNMENT_AND_NON_PROFIT_DONATIONS" => "shopping.gifts",
        "GENERAL_MERCHANDISE_SPORTING_GOODS" => "fun.hobbies",
        "GENERAL_MERCHANDISE_BOOKSTORES_AND_NEWSSTANDS" => "fun.hobbies",
        "ENTERTAINMENT_VIDEO_GAMES" => "fun.games",
        "ENTERTAINMENT_TV_AND_MOVIES" => "bills.subscriptions",
        "ENTERTAINMENT_MUSIC_AND_AUDIO" => "bills.subscriptions",
        "MEDICAL_PHARMACIES_AND_SUPPLEMENTS" => "health.pharmacy",
        "PERSONAL_CARE_GYMS_AND_FITNESS_CENTERS" => "health.fitness",
        "GENERAL_SERVICES_INSURANCE" => "bills.insurance",
        "GOVERNMENT_AND_NON_PROFIT_TAX_PAYMENT" => "bills.taxes",
        _ => {
            const FAMILIES: &[(&str, &str)] = &[
                ("INCOME_", INCOME),
                ("TRANSFER_", MOVE),
                ("LOAN_DISBURSEMENTS_", MOVE),
                ("LOAN_PAYMENTS_", LOANS),
                ("BANK_FEES_", "bills.fees"),
                ("ENTERTAINMENT_", "fun.out"),
                ("FOOD_AND_DRINK_", "food.out"),
                ("GENERAL_MERCHANDISE_", "shopping.general"),
                ("HOME_IMPROVEMENT_", "home.household"),
                ("MEDICAL_", "health.doctor"),
                ("PERSONAL_CARE_", "health.care"),
                ("GENERAL_SERVICES_", "bills.services"),
                ("GOVERNMENT_AND_NON_PROFIT_", "bills.services"),
                ("TRANSPORTATION_", "transport.rides"),
                ("TRAVEL_", "fun.travel"),
                ("RENT_AND_UTILITIES_", "home.utilities"),
            ];
            FAMILIES
                .iter()
                .find(|(prefix, _)| detailed.starts_with(prefix))
                .map_or(UNCATEGORIZED, |(_, slug)| slug)
        }
    }
}

/// what a bank calls an unmatched move that could really be spending or income, so a person
/// should decide. nothing for savings, investment and crypto transfers, because those go to
/// accounts plaid can't list.
pub fn doubtful_move(detailed: &str) -> Option<&'static str> {
    Some(match detailed {
        "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT" => "a card payment",
        "TRANSFER_OUT_ACCOUNT_TRANSFER" => "a transfer to another account",
        "TRANSFER_OUT_TRANSFER_OUT_FROM_APPS" | "TRANSFER_IN_TRANSFER_IN_FROM_APPS" => {
            "a transfer through a payment app"
        }
        "TRANSFER_OUT_WIRE" | "TRANSFER_IN_WIRE" => "a wire transfer",
        "TRANSFER_OUT_OTHER_TRANSFER_OUT" => "a transfer out",
        "TRANSFER_IN_DEPOSIT" => "a deposit",
        "TRANSFER_IN_OTHER_TRANSFER_IN" => "a transfer in",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        GROUPS, INCOME, MOVE, MOVES, UNCATEGORIZED, from_plaid, is_income, is_known, is_move,
        is_within, label,
    };

    /// every detailed category in plaid's v2 taxonomy, checked dec 2026.
    const TAXONOMY: &str = include_str!("../tests/plaid-categories.txt");

    #[test]
    fn every_plaid_category_maps_to_a_real_one() {
        assert_eq!(TAXONOMY.lines().count(), 127);
        for detailed in TAXONOMY.lines() {
            let slug = from_plaid(detailed);
            assert!(is_known(slug), "{detailed} maps to unknown {slug}");
            assert!(
                slug != UNCATEGORIZED || detailed == "OTHER_OTHER",
                "{detailed} is lost"
            );
        }
    }

    #[test]
    fn card_payments_and_transfers_are_not_spending() {
        assert_eq!(from_plaid("LOAN_PAYMENTS_CREDIT_CARD_PAYMENT"), MOVE);
        assert_eq!(from_plaid("TRANSFER_OUT_SAVINGS"), MOVE);
        assert_eq!(from_plaid("LOAN_PAYMENTS_CAR_PAYMENT"), "transport.car");
        assert_eq!(from_plaid("INCOME_SALARY"), INCOME);
        assert_eq!(from_plaid("FOOD_AND_DRINK_SOMETHING_NEW"), "food.out");
        assert_eq!(from_plaid(""), UNCATEGORIZED);
    }

    #[test]
    fn slugs_are_unique_and_labelled() {
        for group in GROUPS {
            for (sub, name) in group.subs {
                let slug = format!("{}.{sub}", group.slug);
                assert!(is_known(&slug));
                assert_eq!(label(&slug), *name);
            }
        }
        for (slug, name) in MOVES {
            assert!(is_known(slug) && is_move(slug));
            // an unnamed move shows as "Moved", because nobody said it was between accounts
            assert_eq!(label(slug), if *slug == MOVE { "Moved" } else { *name });
        }
        assert!(!is_known("move.nope") && !is_known("income.nope"));
        assert!(!is_move("transfers.people") && !is_income("incomes"));
        assert!(!is_known("food"));
        assert!(!is_known("food.nope"));
        assert!(is_within("food.out", "food") && is_within("food.out", "food.out"));
        assert!(!is_within("group12", "group1") && !is_within("food", "food.out"));
    }
}
