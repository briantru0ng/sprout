# web-dashboard-look

## Purpose
the frame, colours, icons and charts of the pages: a calm green money dashboard with the
pages down the left and white cards on the right.

## Where it lives
- `web/index.html`: the side bar and the category picker
- `web/style.css`: every colour, light and dark, as variables at the top
- `web/icons.js`: the icons, and which one each category gets
- `web/app.js`: the pages. `flowColumns` and `drawFlow` make the cash flow picture, and
  `drawHistory` the month by month columns

## Behavior
- light or dark follows the device. under 760px the pages move to a bar along the bottom
- the cash flow page reads `/api/home`, the same answer as the dashboard, so they can't disagree.
  its long view comes from `/api/trends`
- the flow picture always balances: overspending adds a "Beyond income" source, and a group
  with net refunds becomes a "Refunds" source
- each spending group keeps one colour everywhere. green means money in or kept

## Constraints & decisions
- the policy in `src/http.rs` blocks outside files, web fonts and inline styles, so icons are
  drawn by script and widths are set through `node.style`
- a file added to `web/` also needs a route in `src/api.rs`
- colour never stands alone: a name or icon is always beside it
- cancel buttons in a dialog with a text box are `type="button"`, or enter would press them
- only pages with real data behind them get a place in the side bar

_Updated: 2026-12-26_
