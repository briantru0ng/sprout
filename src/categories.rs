//! the spending groups, and how plaid's categories map onto them.

/// money moved between your own accounts. never counted as spending.
pub const MOVE: &str = "move";
/// money earned.
pub const INCOME: &str = "income";
/// plaid had no idea either.
pub const UNCATEGORIZED: &str = "uncategorized";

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
];

/// true for a slug the app knows, so nothing else can be stored.
pub fn is_known(slug: &str) -> bool {
    if [MOVE, INCOME, UNCATEGORIZED].contains(&slug) {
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
                ("LOAN_PAYMENTS_", "bills.loans"),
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

/// true when an unmatched move could really be spending or income, so a person should
/// decide. savings, investment and crypto transfers go to accounts plaid can't list.
pub fn is_doubtful_move(detailed: &str) -> bool {
    matches!(
        detailed,
        "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT"
            | "TRANSFER_OUT_ACCOUNT_TRANSFER"
            | "TRANSFER_OUT_TRANSFER_OUT_FROM_APPS"
            | "TRANSFER_OUT_WIRE"
            | "TRANSFER_OUT_OTHER_TRANSFER_OUT"
            | "TRANSFER_IN_TRANSFER_IN_FROM_APPS"
            | "TRANSFER_IN_DEPOSIT"
            | "TRANSFER_IN_WIRE"
            | "TRANSFER_IN_OTHER_TRANSFER_IN"
    )
}

#[cfg(test)]
mod tests {
    use super::{GROUPS, INCOME, MOVE, UNCATEGORIZED, from_plaid, is_known, label};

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
        assert!(!is_known("food"));
        assert!(!is_known("food.nope"));
    }
}
