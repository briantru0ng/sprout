# categories-you-add

## Purpose
lets a person add a category or a whole group when no built-in one fits, and choose icons.

## Where it lives
- `src/own.rs`: what was added, `Names`, which labels built-in and added ones alike, and `looks`
- `src/categories.rs`: the built-in groups, with `other` for what fits nowhere else
- `web/app.js`: "New category…" in `pick`, `ownCategories`, `setOwn` and `lookEditor` on the budget page
- `web/icons.js`: `PICTURES` to choose from, and `pictureOf` and `tint`, which put your choice first
- `tests/test_own.py`

## Behavior
- a category's slug is `<group>.own<number>`, so renaming touches no purchase and totals work unchanged
- an added group's slug is `group<number>`, or `income.group<number>` for money in, so every test for
  income holds without knowing it. the slug is a category too, for what is filed right under the group
- the csv shows names instead of numbers
- removing one also removes its rules, guesses, limit and icon, and purchases go back to how they were
  sorted. a group takes its categories with it
- categories can go under income and moves too, `NOT_SPENDING`, and then count like the built-in ones there.
  those have no limit. test with `is_income` and `is_move`, or their sql forms, never against the plain slug
- money in is split over your own groups in `earned`, which the cash flow picture draws as sources
- an icon is a drawing's name, or an emoji or two letters shown as text

## Constraints & decisions
- the local model is never offered one under income, moves or transfers
- what a group counts as is set once, or old purchases would move between spending and income
- only added groups can change colour. the built-in ones were checked next to each other for the ring, where
  added ones come last before the uncategorized
- numbers are never reused, or an old page could file into the wrong category
- anything that shows a category must use `Names::label`, or `title` when it can be a group. anything that lists
  spending groups uses `Names::spending`, not `GROUPS`

_Updated: 2026-12-27_
