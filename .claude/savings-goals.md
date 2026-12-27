# savings-goals

## Purpose
splits savings between goals. one account can hold many goals, and a goal can use many accounts.

## Where it lives
- `src/goals.rs`: progress, pace and saving a goal. the account list and balances come from `src/worth.rs`
- `src/api.rs`: `/api/goals`, `/api/goal` and `/api/goal/remove`, with the checks
- `web/app.js`: `goals` is the page, `goalCards` a card per account, `division` its split and `setGoal` the dialog
- `tests/test_own.py`

## Behavior
- a goal's part of an account is a set amount, or null for all that's left after the set amounts
- pace is growth per 30 days over the last 90, only for goals with what's left, and only once
  there are 28 days of balances
- with a date it shows what is needed each month, and warns when a known pace is below that

- accounts of the savings type come first and are ticked for a new goal, see `savings-money-set-aside.md`

## Constraints & decisions
- one goal per account can have what's left. an index in the database enforces it, or a dollar
  would count twice
- a set amount can't be more than the account has free. if the balance drops later, the page says
  the goals have more than the account holds
- set amounts change only by hand, because nothing in the bank's data says which goal a deposit is for
- debts can't count. a disconnected account is left out and mentioned, because its balance is old
- `store::open` turns goals from the old `goal_accounts` table into ones with all that's left

_Updated: 2026-12-26_
