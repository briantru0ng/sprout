# accounts-by-hand

## Purpose
counts accounts plaid can't connect, like a healthequity hsa, from a balance you type now and then, or healthequity's live balance if plaid can sign in.

## Where it lives
- `src/held.rs`: the kinds, saving and removing an account, and its monthly changes
- `src/store.rs`: the `held` table has the newest typed balance, `held_monthly` what changes it
- `src/plaid.rs`: `HEALTH_EQUITY`, `link_token` with `is_balance`, and `live_accounts`
- `src/api.rs`: `/api/account` and `/api/account/remove`, with the checks
- `web/app.js`: `heldList` on the accounts page and `setHeld`, the dialog
- `web/connect.html`: points here when plaid says a bank isn't supported
- `tests/test_held.py`

## Behavior
- each save records one balance on one day. the newest day is the balance, and an older one only
  fills in the past
- an empty balance on an existing account changes the name or kind and leaves its date alone
- up to 10 amounts can come or go each month, each on its own day, like a contribution and fees.
  they are counted from the newest typed balance. the last day stands in when a month is too short.
  one due on the day typed is taken to be in it
- a negative day counts from the month's end, down to -5, and a rate on one goes by that same month
- one can be a rate instead: a year of its own balance (interest) or a month of another account's
  (healthequity's investment fee). `month_behind` picks the month: the one before, or on a month's last
  day that month itself. it goes by the average of each day's balance, and days before the first known
  one use that one
- "where it's invested" in the dialog isn't stored. it is the account the first fee goes by, and choosing
  one adds healthequity's fee, 0.03% on the 7th. a single other hsa is chosen for a new account
- `refresh` works that out again after every sync and save, and rewrites only days after the typed one
- `/connect?only=balance` signs in to healthequity and turns any other bank away
- there are no transactions, so it never changes spending, income or what was set aside
- goals can use it

## Constraints & decisions
- it is an ordinary account under the hidden `manual` bank it shares with loans, so net worth and
  its history need no second path. it is never synced, listed as a bank or disconnected
- a kind is kept as the type and subtype a bank would report, so `worth.rs` sorts it by its usual
  rules, names included
- debts aren't offered. those go on the loans page, which follows their payments
- plaid lists healthequity (`ins_133453`) with auth, identity and balance only, checked 2026-12-27.
  asking for `transactions` or `investments` can't work there. plaid won't start with balance alone,
  so we ask for identity, which can't move money, and never fetch it
- its balance is asked for live, because plaid's own copy isn't refreshed without transactions
- it isn't known yet whether that sign-in gets past healthequity's passkeys
- a new account shortens the net worth line until older balances are typed in, like a new bank does

_Updated: 2026-12-27_
