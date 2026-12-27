# web-dashboard-look

## Purpose
the frame, colours, icons and charts of the pages: a calm green money dashboard with the
pages down the left and white cards on the right.

## Where it lives
- `web/index.html`: the side bar and the category picker
- `web/style.css`: every colour, light and dark, as variables at the top
- `web/layout.js`: the cards you can move, see `page-layout-editing.md`
- `web/icons.js`: the icons, and which one each category gets
- `web/app.js`: the pages. `flowColumns` and `drawFlow` make the cash flow picture, and
  `drawHistory` the month by month columns

## Behavior
- light or dark follows the device until one is chosen in settings. there are four colour themes too.
  `web/theme.js` keeps both choices on that device
- choosing one fades the whole page over with a view transition, except when the device asks for
  less motion
- the pages can be dragged into another order, kept on that device. `arrange` does it with pointer events,
  because html's own dragging doesn't work by touch. a finger has to rest first, since sliding scrolls
  the bar. alt and an arrow key do the same
- under 760px the pages move to a bar along the bottom, which scrolls sideways
- the cash flow page reads `/api/home`, the same answer as the dashboard, so they can't disagree.
  its long view comes from `/api/trends`. the net worth page has its own note
- the dashboard shows spending by group as a ring or as bars. the ring's order, `RING`, was checked
  for colour blindness in light and dark, so a new group needs a checked place in it
- "needs a look" has its own page, with a count in the side bar set by every read of `/api/home`.
  it shows five items and folds the rest away. it stays open while you work through it
- on that page, ticked transactions are filed together through `/api/category`, which takes a list and
  saves all or none. "select all" opens the folded ones first, so nothing is filed unseen. transfers
  can't be ticked, because their question is about two sides
- signing in and setting up the authenticator share one frame, `door`: a green panel beside the form, or
  above it on a phone. its sprouts are drawn by script
- the flow picture always balances: spending and saving more than came in adds a "Beyond income" source, and
  a group with net refunds becomes a "Refunds" source
- `shortfall` says under it why. saving a lot causes it without overspending, and so do deposits nobody has
  sorted, which `/api/home` adds up as `unsorted_in`
- it also shows money moved into savings, see `savings-money-set-aside.md`
- each spending group keeps one colour everywhere. the net worth page reuses the same colours for
  kinds of account. green means money in or kept

## Constraints & decisions
- on a phone every field's text is 16px or more, or safari zooms the page in and leaves it there
- a table whose rows become grids on a phone needs `display: block` on itself and its body, and long bank
  names are cut to two lines there. the dialog shows the whole name
- the policy in `src/http.rs` blocks outside files, web fonts and inline styles, so icons are
  drawn by script and widths are set through `node.style`
- a theme changes the page, cards, buttons and `--mark`. the group colours, `--leaf` and `--in` stay, so a chart
  reads the same in each and green still means money in. text in every theme has a contrast of 4.5 or more
- each colour is one `light-dark()` pair, so your choice and the device use the same list
- `theme.js` is a plain script in the head, because a module runs too late and dark would flash white
- a file added to `web/` also needs a route in `src/api.rs`
- colour never stands alone: a name or icon is always beside it
- cancel buttons in a dialog are `type="button"`, or enter would press them
- only pages with real data behind them get a place in the side bar. settings sits below them, and the local ai
  page is there only while its server answers. hidden pages keep their place when the others are dragged

_Updated: 2026-12-27_
