# cashflow-month-year-trends

## Purpose
the long view on the cash flow page: income against spending for 12 months, and this year
against last year.

## Where it lives
- `src/trends.rs`: answers `/api/trends`
- `web/app.js`: `history`, `drawHistory` and `yearly`
- `tests/test_plan.py`: coverage

## Behavior
- months before the first transaction are left out, not shown as zero
- half-seen months are marked `part` and stay out of the average savings rate

## Constraints & decisions
- last year is cut at today's date, because a part year against a whole one always looks good
- without history back to last january the comparison is left out

_Updated: 2026-12-26_
