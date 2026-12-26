# ledger-transfer-matching

## Purpose
decides what counts as spending, so paying a card from checking isn't counted twice.

## Where it lives
- `src/transfers.rs`: pairs the two halves of a transfer
- `src/categories.rs`: the spending groups and plaid's categories mapped onto them
- `src/store.rs`: the `ledger` view, the single place that decides how a row counts
- `src/report.rs`: totals and the "needs a look" list

## Behavior
- a pair needs exact opposite amounts, different accounts, at most 5 days apart, and at least
  one side that plaid calls a transfer or card payment
- both sides look like a transfer and only one account fits: matched. otherwise: suggested
- your category beats a merchant rule, which beats a loan you linked the payment to, which beats the local model's guess, which beats plaid's
  own category. a guess only applies where plaid was lost or unsure
- filing a matched transaction as spending rejects the match for good
- each item to review says where the money went, what the bank called it and what each answer does.
  money that arrived can be marked as income in one press, except a payment on a card

## Constraints & decisions
- every total reads the `ledger` view, so two screens can't disagree
- loan accounts never count, so a car payment is spending once, from checking
- savings and investment transfers with no visible other side are not flagged

_Updated: 2026-12-26_
