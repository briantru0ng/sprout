# savings-money-set-aside

## Purpose
lets you say which cash accounts are for saving, and shows what went into them each month on the
cash flow page.

## Where it lives
- `src/store.rs`: `accounts.own_subtype`, the `savers` view and `set_subtype`
- `src/report.rs`: `set_aside`, part of `/api/home`
- `src/api.rs`: `/api/account/type`
- `web/app.js`: `typePicker` on the accounts page, `flowColumns` and `savings` on the cash flow page
- `tests/test_savings.py`

## Behavior
- the bank's subtype decides until you choose checking or savings. a sync never changes your choice
- `savers` is the only place that decides what a savings account is. goals read it too
- set aside is the net of rows that count as moved or income in those accounts. in the flow picture it comes out
  of "Left over". more out than in becomes a "From savings" source

## Constraints & decisions
- the savings side is read, because reading both halves of a transfer would count it twice. so a
  transfer shows in the month it arrived
- the exception is a row you filed as `move.savings` with no other half, shown as "Other savings". it
  waits while a savings account has an equal unmatched amount within `MAX_GAP` days, or it would count twice
- a matched move between two savings accounts is skipped, also when its halves fall in two months
- income that lands in a savings account, like pay or interest, is income and set aside at once. it comes
  in on the left of the flow picture and goes out to savings, so nothing counts twice
- cash accounts only. every row of an investment account counts as moved, trades included
- income, spending and the savings rate don't change, because set aside money was never spent

_Updated: 2026-12-26_
