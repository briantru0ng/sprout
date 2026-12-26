# demo-mode

## Purpose
shows the whole app with made-up data, for testing without a bank, plaid or tailscale.

## Where it lives
- `src/demo.rs`: the banks and purchases
- `src/config.rs`: `DEMO=on`, and everything it switches off
- `src/sync.rs`: `sync_item` asks `demo::fetch` instead of plaid

## Behavior
- login `demo`, code `000000`, until `sprout enroll demo` replaces it
- data has plaid's shape and goes through `save_sync`, so the real logic runs on it
- the same day always gets the same purchases. the cursor is the last day made
- the second bank always wants a new sign-in. the third has only investments and no purchases
- a student loan entered by hand, paid from checking on the 22nd
- three savings goals sharing one account, and one interest deposit that needs a decision, are there to be seen

## Constraints & decisions
- demo is a mode of the whole app, never a login beside the real one. the fixed code is safe
  only because that process can't open the real database
- plain http on localhost is allowed in demo mode only, with a differently named cookie

_Updated: 2026-12-26_
