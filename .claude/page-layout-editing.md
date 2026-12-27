# page-layout-editing

## Purpose
lets a person drag, resize and hide the cards of a page.

## Where it lives
- `web/layout.js`: `board` lays the cards out, `editLayout` is the button, and the dragging
- `web/app.js`: each page passes its cards to `board`, made with `card(id, name, width, node)`
- `web/dom.js`: `el` and `svg`, shared by both
- `web/style.css`: `.board`, `.slot`, `.handle` and `.land`

## Behavior
- widths are twelfths of the page: a third, half, two thirds or all. under 1080px every card is full width
- the headline figures are one card, and can be put in order or hidden inside it too
- kept on the device in `localStorage`, by page. one kind of account on the net worth page has its own layout
- a card stretches down to the next one, or to the bottom of the page, so columns end level. the headline
  figures share the extra height between their rows
- a card that is new since the layout was saved goes after the one it normally follows
- arrow keys on a grip move a card too, and escape calls a drag off

## Constraints & decisions
- cards take as many 2px rows as they are tall, set by `fill`, which then stretches each into the space under it.
  a stretched card hides changes in its content's height, so a `MutationObserver` runs `fill` again. widths and rows go through `node.style` or classes, since the policy blocks inline styles
- zoom and screen scaling can draw a 2px row as 1.99px, so `fill` asks the browser for the real height. counting on 2px
  made cards overlap at 110%
- a line shows where the card will land, and nothing moves until you let go. moving cards during the drag made
  them jump back and forth under the pointer
- what is on a card is `inert` while you arrange, so a drag can't press it
- a finger drags only by the grip, so the rest of the card still scrolls the page
- a card's id must stay the same from day to day, so it can't hold a date or an amount

_Updated: 2026-12-27_
