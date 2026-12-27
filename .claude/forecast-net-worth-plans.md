# forecast-net-worth-plans

## Purpose
shows where net worth could go from here, for up to four saved plans with events like stopping work or buying a home.

## Where it lives
- `src/forecast.rs`: `usual` reads the ledger, `begin` sorts balances, `simulate` plays the years, `forecast` answers `/api/forecast`
- `src/store.rs`: `forecasts`, `forecast_events` and `forecast_skips`. the birth year is `born` in `meta`
- `src/api.rs`: `save_plan`, `plan_event`, `remove_plan` and `skip_accounts`, with the checks
- `web/app.js`: `forecast` is the page, `counting` its accounts tab, `setPlan` and `setEvent` the dialogs. the line is `drawWorth`
- `src/demo.rs`: two sample plans
- `tests/test_forecast.py`, and unit tests beside `simulate`

## Behavior
- one step per calendar year, in whole cents of that year's money, brought back to today's for the answer.
  the first step is only what is left of this year
- income and living costs are the last 12 full months, or fewer. typed figures win
- a gap comes from cash, investments, other, retirement and then health savings. retirement is raised by the tax rate
- turning an account off covers every plan. only the ones turned off are stored, so a new account counts
- results are worked out on each request and never stored

## Constraints & decisions
- loan payments are kept apart from living costs, or they would go on after the loan is paid. a loan that is
  turned off gives its payments back to living costs, since the money still leaves
- banks don't say which loan a payment was for, so theirs are split by what each still owes
- a payment below the interest leaves the loan flat. letting it grow for decades would swamp the rest
- interest and dividends aren't income here, because growth already covers them
- cards come off cash, as if paid in full
- an event from an earlier year is skipped and marked, because the balances and the ledger already show it
- cash goes below zero once everything is used up, so the line shows how big the gap is
- there is no chance of success, and no plaid access for holdings. the owner chose both
- the local model never touches this page

_Updated: 2026-12-27_
