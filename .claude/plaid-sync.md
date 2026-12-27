# plaid-sync

## Purpose
keeps a local copy of transactions and balances up to date with plaid, nightly and on request.

## Where it lives
- `src/plaid.rs`: api calls, paging, error codes
- `src/sync.rs`: the 2am schedule, retries, one sync at a time
- `src/store.rs`: tables, and `save_sync`, which writes one update atomically
- `src/crypto.rs`: aes-256-gcm for bank tokens, inside the encrypted database
- `tests/fake_plaid.py`, `tests/test_app.py`: end-to-end coverage

## Behavior
- each bank has a cursor. changes and the new cursor are saved in one transaction
- "due" compares dates, so a run missed while the machine was off still happens
- a new bank is re-synced every 3 minutes until plaid says its history is complete
- a settled purchase replaces its pending version and keeps your category
- each separate space uses its own plaid keys. only one sync runs at a time across all spaces

## Constraints & decisions
- plaid's webhooks can't reach a tailnet, so everything is polled
- only the `transactions` product is requested: no account numbers, no moving money. healthequity is
  the exception, see `accounts-by-hand.md`
- in demo mode `call` refuses everything, see `demo-mode.md`
- calls go through the `curl` binary with secrets on stdin, never in arguments
- amounts are whole cents parsed from text, never floats
- the `manual` item holds loans and accounts entered by hand. it has no token, so syncing and the bank list skip it
- the plaid trial allows 10 connections ever, so repair a bank instead of re-adding it

_Updated: 2026-12-27_
