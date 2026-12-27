# cashflow-month-year-trends

## Purpose
the long view on the cash flow page: income against spending for up to 12 months, and this year
against last year.

## Where it lives
- `src/trends.rs`: answers `/api/trends`
- `web/app.js`: `history` picks how far back, `monthly` fills the card, `drawHistory` and `yearly`
- `tests/test_plan.py`: coverage

## Behavior
- months before the first transaction are left out, not shown as zero
- spending is stacked by group, in the colours and order of the dashboard's ring. income stays green
- 3 months, 6 months and 1 year count the current month. the choice lasts until the page is reloaded
- half-seen months are marked `part` and stay out of the average savings rate

## Constraints & decisions
- a group with net refunds can't be drawn, so the other blocks shrink to end at what was really spent. the
  figures table has the true amounts
- last year is cut at today's date, because a part year against a whole one always looks good
- without history back to last january the comparison is left out

_Updated: 2026-12-27_
