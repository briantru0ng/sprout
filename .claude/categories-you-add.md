# categories-you-add

## Purpose
lets a person add a category when no built-in one fits.

## Where it lives
- `src/own.rs`: the added categories, and `Names`, which labels built-in and added ones alike
- `src/categories.rs`: the built-in groups, with `other` for what fits nowhere else
- `web/app.js`: "New category…" in `pick`, and `ownCategories` on the budget page
- `tests/test_own.py`

## Behavior
- the slug is `group.own<number>`, so renaming touches no purchase and totals work unchanged
- the csv shows the name instead of the number
- removing one also removes its rules and guesses, and purchases go back to how they were sorted

## Constraints & decisions
- only categories can be added, not groups, because groups carry colours, limits and pie order
- numbers are never reused, or an old page could file into the wrong category
- anything that shows a category must use `Names::label`, not `categories::label`

_Updated: 2026-12-26_
