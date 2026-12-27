# net-worth-by-account-kind

## Purpose
shows what all accounts add up to, split into cash, retirement, investments, health savings and
debt, and how each has moved over time.

## Where it lives
- `src/worth.rs`: sorts accounts into kinds and answers `/api/worth`
- `web/app.js`: `worth`, `drawWorth` for the line, which the forecast page draws with too, `makeup`, `bars` and `pie` for the split, `holdings`
- `src/store.rs`: `set_subtype` keeps the type you choose on the accounts page, in `own_subtype`
- `src/demo.rs`: `record_past` makes up older balances
- `tests/test_worth.py`: coverage

## Behavior
- `view` picks one kind and `range` how far back. an unknown view falls back to everything
- only what the connected accounts allow is offered: no tab for a kind you don't have, no split
  with fewer than two parts, no range until there are two days
- the line starts on the first day every account in view has a balance, and has at most 61 points

## Constraints & decisions
- the total must equal the dashboard's net worth. both skip disconnected banks and non-usd accounts
- names count as well as types, because some banks report a 457(b) as a plain brokerage account
- names can mislead too, like a "retirement healthcare savings" plan, so a type you choose beats both. a sync
  never changes it, and the forecast follows it
- starting earlier would make a newly added account look like a gain
- debts stay out of the split, because a pie can't show a negative slice
- the pie is a ring with its total in the middle, drawn in colour order. that order was checked for colour blindness, so keep it
- plaid is never asked for investments, so there are balances but no single stocks, and growth
  can't be told apart from deposits

_Updated: 2026-12-27_
