# loans-by-hand

## Purpose
tracks loans from lenders plaid can't reach, like mohela, and lowers them as payments leave a bank account.

## Where it lives
- `src/loans.rs`: the balance, its payments and the payees to choose from
- `src/store.rs`: the `loans` and `loan_parts` tables, and `loan` in the `ledger` view
- `src/api.rs`: `/api/loans`, `/api/loan/payees`, `/api/loan` and `/api/loan/remove`, with the checks
- `web/app.js`: `loans` is the page, `loanList` the ones entered by hand and `setLoan` the dialog. loans a bank
  reports are listed there too
- `tests/test_loans.py`

## Behavior
- today's balance is the last one entered, less payments settled after that day, plus simple interest
- it is worked out again after every sync, and every day since the entered one is rewritten,
  because a bank can report a payment late
- one bill can hold up to 20 loans, each with its own rate. a payment is split between them by what each
  still owes, because the bank doesn't say how the lender splits it. net worth sees one account
- `due` holds the split you typed, on every loan of a bill or on none. it is used as proportions, so it
  still fits when a payment is bigger or smaller. what a nearly paid loan can't take goes to the others
- the page lists how the last 12 payments were split. with none since the entered day, it shows the
  newest older one as an example that changes nothing
- the dialog draws the split while you type. it assumes a month of interest, so it can differ slightly
- a payment covers interest first. one that bounced comes back negative and is owed again
- a linked payment counts as spending under `bills.loans`, whatever the bank called it, and is never
  matched as a transfer. a category or rule of your own still wins

## Constraints & decisions
- a loan is an ordinary account under a hidden bank with the status `manual`, so net worth and its
  history need no second path. it isn't a connection, so it is never synced, listed or disconnected
- payments are found by account and merchant key together. an index allows a pair on one bill only,
  or a dollar would lower two of them
- payments on the entered day are taken to be in that balance already
- `store::open` moves loans saved with a single balance and rate into `loan_parts`
- the entered day can be at most two years back, because the bank's payments go no further
- the lender's own number is right and ours is an estimate, so the page always shows how it came about

_Updated: 2026-12-26_
