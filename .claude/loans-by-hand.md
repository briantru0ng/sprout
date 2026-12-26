# loans-by-hand

## Purpose
tracks loans from lenders plaid can't reach, like mohela, and lowers them as payments leave a bank account.

## Where it lives
- `src/loans.rs`: the balance, its payments and the payees to choose from
- `src/store.rs`: the `loans` table, and `loan` in the `ledger` view
- `src/api.rs`: `/api/loans`, `/api/loan/payees`, `/api/loan` and `/api/loan/remove`, with the checks
- `web/app.js`: `loanCard` on the accounts page and `setLoan`, the dialog
- `tests/test_loans.py`

## Behavior
- today's balance is the last one entered, less payments settled after that day, plus simple interest
- it is worked out again after every sync, and every day since the entered one is rewritten,
  because a bank can report a payment late
- a payment covers interest first. one that bounced comes back negative and is owed again
- a linked payment counts as spending under `bills.loans`, whatever the bank called it, and is never
  matched as a transfer. a category or rule of your own still wins

## Constraints & decisions
- a loan is an ordinary account under a hidden bank with the status `manual`, so net worth and its
  history need no second path. it isn't a connection, so it is never synced, listed or disconnected
- payments are found by account and merchant key together. an index allows a pair on one loan only,
  or a dollar would lower two loans
- payments on the entered day are taken to be in that balance already
- the entered day can be at most two years back, because the bank's payments go no further
- the lender's own number is right and ours is an estimate, so the page always shows how it came about

_Updated: 2026-12-26_
