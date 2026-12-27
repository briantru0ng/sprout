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
- filing a matched transaction as something else marks the pair `filed`. it stays apart while either half
  is filed that way, and is matched again once it isn't. `rejected` is your own no to a pair, and is for good
- a match beats a merchant rule in `category` too, so a transfer is never labelled as spending
- an income rule skips money going out, or buying from your employer would be negative income
- "always" leaves transactions with their own choice alone. `/api/category` answers how many in `left`, the
  page asks, and `all` changes them
- each item to review says where the money went, what the bank called it and what each answer does.
  money that arrived can be marked as income in one press, except a payment on a card
- `move` has more exact names, `MOVES`, like `move.savings`. all of them count as moved. test with
  `is_move` or `is_move_sql`, never against `move` alone
- what arrives on a connected loan claims the payment that left a cash account: same amount, at most 5 days
  apart, and nothing else fits as well. it is kept in `loan_payments`, never pairs with anything, and counts
  under `bills.loans` if the bank called it a transfer. this undoes an earlier match, unless it was with a card
- money by zelle with no other half is always asked about, even if the bank calls it an account transfer
- a line of activity filed as a move has `from` and `to`, each an account's name, digits and bank. the
  side nobody matched is null, and the page says "another account" instead of guessing
- a matched pair is one line of activity: the amount, and from which account to which. a half steps aside only
  when the other half fits the same month, search and account. the half you filed is the one shown, so its
  name isn't lost. the dialog still has the bank's words, and the csv keeps both halves
- the `transfers` group is the opposite: money sent to someone else, which is spending

## Constraints & decisions
- plaid's app transfers and wires stay a move until you decide, because they can be either. nothing is
  filed under `transfers` by itself, and the local model can't pick it or any move
- every total reads the `ledger` view, so two screens can't disagree
- loan accounts never count, so a car payment is spending once, from checking
- savings and investment transfers with no visible other side are not flagged

_Updated: 2026-12-26_
