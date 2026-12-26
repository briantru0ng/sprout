# budget-limits-and-bills

## Purpose
a monthly limit per spending group with a warning before it is passed, and a list of the
bills that come back every month.

## Where it lives
- `src/plan.rs`: limits, the forecast and each bill's state. answers `/api/plan`
- `src/facts.rs`: `repeats` finds the bills, `over_limit` tells the dashboard
- `src/store.rs`: the `limits` table
- `web/app.js`: `budget`, `limits`, `setLimit` and `bills`
- `tests/test_plan.py`: coverage

## Behavior
- limits are per group, never per subcategory, and hold for every month until changed
- a bill is three charges 25 to 35 days apart of similar size. five days past its date it is
  late, and 62 days after its last charge it counts as cancelled
- a bill at a bank that isn't syncing is "unknown", never late

## Constraints & decisions
- the forecast counts bills once at full price and stretches only the rest over the month,
  because a plain daily rate turns rent on the 1st into a false alarm
- going over a limit always shows on the dashboard. the local model can't leave it out
- no pace is worked out before day 7

_Updated: 2026-12-26_
