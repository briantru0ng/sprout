//! finds the two halves of money moved between your own accounts.

use std::collections::{HashMap, HashSet};
use crate::date::Day;

/// card payments can take most of a week to show on both sides
pub const MAX_GAP: Day = 5;

/// a posted transaction that could be half of a transfer.
#[derive(Clone, Debug)]
pub struct Half {
    pub id: String,
    pub account: String,
    pub day: Day,
    /// cents, positive when money left the account
    pub amount: i64,
    /// true when the category already says this is a transfer or card payment
    pub hinted: bool,
}

/// two transactions that look like one transfer.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub out_id: String,
    pub in_id: String,
    /// false when a person should confirm it
    pub certain: bool,
}

/// one possible pairing.
struct Edge<'a> {
    out: &'a Half,
    into: &'a Half,
    /// both sides look like a transfer, not just one
    strong: bool,
    gap: Day,
}

/// pairs outflows with inflows. amounts must match exactly, accounts must differ, and at
/// least one side must already look like a transfer, or a $20 refund would pair with an
/// unrelated $20 lunch.
pub fn find(halves: &[Half], rejected: &HashSet<(String, String)>) -> Vec<Pair> {
    let mut inflows: HashMap<i64, Vec<&Half>> = HashMap::new();
    for half in halves.iter().filter(|h| h.amount < 0) {
        inflows.entry(-half.amount).or_default().push(half);
    }
    let mut edges = Vec::new();
    for out in halves.iter().filter(|h| h.amount > 0) {
        for into in inflows.get(&out.amount).into_iter().flatten() {
            let gap = (out.day - into.day).abs();
            let possible = out.account != into.account
                && gap <= MAX_GAP
                && (out.hinted || into.hinted)
                && !rejected.contains(&(out.id.clone(), into.id.clone()));
            if possible {
                edges.push(Edge {
                    out,
                    into,
                    strong: out.hinted && into.hinted,
                    gap,
                });
            }
        }
    }
    // best evidence first. ids break ties so every run gives the same answer
    edges.sort_by_key(|e| {
        (
            !e.strong,
            e.gap,
            e.out.day,
            e.out.id.clone(),
            e.into.id.clone(),
        )
    });

    let (mut used, mut pairs) = (HashSet::new(), Vec::new());
    for edge in &edges {
        if used.contains(&edge.out.id) || used.contains(&edge.into.id) {
            continue;
        }
        used.insert(&edge.out.id);
        used.insert(&edge.into.id);
        pairs.push(Pair {
            out_id: edge.out.id.clone(),
            in_id: edge.into.id.clone(),
            certain: edge.strong && !is_ambiguous(edge, &edges),
        });
    }
    pairs
}

/// money that left a cash account and may have paid a loan.
#[derive(Clone, Debug)]
pub struct Payment {
    pub id: String,
    pub day: Day,
    /// cents, positive
    pub amount: i64,
    /// true when it is already filed as spending, not as a transfer
    pub spent: bool,
}

/// finds what paid each amount that arrived on a loan. one already filed as spending wins. a
/// transfer is only taken when no other fits, or money put into savings could pass for a payment.
pub fn loan_payments(arrived: &[(Day, i64)], left: &[Payment]) -> HashSet<String> {
    let mut found = HashSet::new();
    for (day, amount) in arrived {
        let fits = |p: &&Payment| p.amount == *amount && (p.day - day).abs() <= MAX_GAP;
        let (spent, moved): (Vec<_>, Vec<_>) = left.iter().filter(fits).partition(|p| p.spent);
        let choice = if spent.is_empty() { moved } else { spent };
        if let [only] = choice[..] {
            found.insert(only.id.clone());
        }
    }
    found
}

/// true when either half could just as well belong to a different pair of accounts.
/// two equal payments between the same two accounts are fine: any pairing is right.
fn is_ambiguous(chosen: &Edge, edges: &[Edge]) -> bool {
    edges.iter().any(|other| {
        let shares_half = other.out.id == chosen.out.id || other.into.id == chosen.into.id;
        let other_accounts =
            other.out.account != chosen.out.account || other.into.account != chosen.into.account;
        other.strong && shares_half && other_accounts
    })
}

#[cfg(test)]
mod tests {
    use super::{Half, Pair, Payment, find, loan_payments};
    use std::collections::HashSet;

    /// builds one half. amounts are cents, positive means money out.
    fn half(id: &str, account: &str, day: i64, amount: i64, hinted: bool) -> Half {
        Half {
            id: id.into(),
            account: account.into(),
            day,
            amount,
            hinted,
        }
    }

    /// runs the matcher with nothing rejected and returns (out, in, certain).
    fn run(halves: &[Half]) -> Vec<(String, String, bool)> {
        let found = find(halves, &HashSet::new());
        found
            .into_iter()
            .map(|p: Pair| (p.out_id, p.in_id, p.certain))
            .collect()
    }

    #[test]
    fn a_loan_takes_the_only_payment_that_fits() {
        let left = |id: &str, day, spent| Payment {
            id: id.into(),
            day,
            amount: 500,
            spent,
        };
        let paid = |list: &[Payment]| {
            let mut ids: Vec<String> = loan_payments(&[(10, 500)], list).into_iter().collect();
            ids.sort();
            ids
        };
        assert_eq!(paid(&[left("a", 8, false)]), ["a"]);
        assert!(paid(&[left("a", 4, false)]).is_empty());
        // either could be the one, so neither is taken
        assert!(paid(&[left("a", 8, false), left("b", 9, false)]).is_empty());
        assert_eq!(paid(&[left("a", 10, false), left("b", 9, true)]), ["b"]);
    }

    /// shorthand for an expected pair.
    fn pair(out: &str, into: &str, certain: bool) -> (String, String, bool) {
        (out.into(), into.into(), certain)
    }

    #[test]
    fn card_payment_from_checking_is_certain() {
        let halves = [
            half("a", "checking", 10, 50_000, true),
            half("b", "visa", 12, -50_000, true),
        ];
        assert_eq!(run(&halves), [pair("a", "b", true)]);
    }

    #[test]
    fn needs_exact_amount_other_account_and_nearby_day() {
        let out = half("a", "checking", 10, 50_000, true);
        for other in [
            half("b", "visa", 10, -50_001, true),
            half("b", "checking", 10, -50_000, true),
            half("b", "visa", 16, -50_000, true),
        ] {
            assert_eq!(run(&[out.clone(), other]), []);
        }
    }

    #[test]
    fn refund_never_pairs_with_an_unrelated_purchase() {
        let halves = [
            half("a", "checking", 10, 2_000, false),
            half("b", "visa", 10, -2_000, false),
        ];
        assert_eq!(run(&halves), []);
    }

    #[test]
    fn one_sided_evidence_asks_first() {
        let halves = [
            half("a", "checking", 10, 50_000, false),
            half("b", "visa", 10, -50_000, true),
        ];
        assert_eq!(run(&halves), [pair("a", "b", false)]);
    }

    #[test]
    fn same_amount_from_two_accounts_asks_first() {
        let halves = [
            half("a", "checking", 10, 50_000, true),
            half("b", "savings", 11, 50_000, true),
            half("c", "visa", 11, -50_000, true),
        ];
        assert_eq!(run(&halves), [pair("b", "c", false)]);
    }

    #[test]
    fn repeat_payments_between_the_same_accounts_are_certain() {
        let halves = [
            half("a", "checking", 10, 50_000, true),
            half("b", "checking", 13, 50_000, true),
            half("c", "visa", 11, -50_000, true),
            half("d", "visa", 14, -50_000, true),
        ];
        assert_eq!(run(&halves), [pair("a", "c", true), pair("b", "d", true)]);
    }

    #[test]
    fn rejected_pair_stays_rejected() {
        let halves = [
            half("a", "checking", 10, 50_000, true),
            half("b", "visa", 10, -50_000, true),
        ];
        assert_eq!(
            find(&halves, &HashSet::from([("a".into(), "b".into())])),
            []
        );
    }
}
