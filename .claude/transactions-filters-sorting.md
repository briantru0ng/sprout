# transactions-filters-sorting

## Purpose
finding purchases on the transactions page: search, filters and the order of the list.

## Where it lives
- `src/report.rs`: `activity` filters and pages, `order` turns a sort's name into sql
- `web/app.js`: `activity` draws the form, `SORTS` names the orders
- `tests/test_app.py`: `test_dates_amounts_categories_and_sorting`

## Behavior
- `/api/activity` takes `q`, `account`, `group`, `category`, `from`, `to`, `min`, `max`, `sort`, `month`
  and `offset`. every one lives in the page's address, so back and reload keep them
- without dates or a search it shows one month. dates replace the month, both ends count, and either can
  stay open. a search without dates covers all history
- amounts are in dollars and go by size, so a refund of $20 is found by "at least 20"
- the total above the list follows the same filters as the list
- the month sits in the page's header, the search on its own line and the filters in a row of pills below, lit when
  used. sorting is on the list itself. a pill is as wide as its choice, or one long account name stretches it
- choosing from a list applies at once. dates and amounts wait for "apply" or enter, because a date
  field changes on every key

## Constraints & decisions
- a sort's name picks from a fixed list and never reaches the sql. every order ends in `id`, or lines
  with equal values could repeat or go missing between pages
- the same filter runs on the other half of a transfer, see `ledger-transfer-matching.md`. a new filter
  belongs in `fits`, so both halves are judged alike
- a category is dropped when the group changes, since it can't match there
- sorting and paging stay in sql. with 300,000 transactions, sorting all history took about a second and
  13 MB of RAM, and 30 MB at 200,000 lines deep

_Updated: 2026-12-27_
