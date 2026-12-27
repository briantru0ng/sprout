# family-spaces

## Purpose
gives each family member a private space on the same server, which they set up themselves.

## Where it lives
- `src/config.rs`: `SEPARATE_LOGINS`, and each person's file and key
- `src/sync.rs`: `Spaces`, `App` (one per space), `Turns`, and `access` for plaid keys
- `src/api.rs`: `check` says whose device it is, `signed_in` picks the space, `set_up` the authenticator, `save_keys` the plaid keys
- `src/session.rs`: `start_setup` and `finish_setup`
- `web/app.js`: `firstVisit`, `enrolling`, `plaidForm`, `ownSpace`
- `tests/test_spaces.py`: coverage

## Behavior
- `ALLOWED_LOGINS` share the main space, with the plaid keys in `.env`. each login in
  `SEPARATE_LOGINS` has its own database, plaid keys and authenticator
- any allowed device can sign in to any account by email, see `auth-authenticator-codes.md`
- the first visit from a person's own device shows a qr code. it works only while the space has no authenticator and no banks
- replacing an authenticator in the browser takes a session and a code from the old one
- plaid keys are saved only after plaid accepts them, and never sent back to the page
- the client id can't change while banks are connected, because their tokens belong to it
- forecast plans and accounts entered by hand are per space too, and a space can start with accounts by hand before it has plaid keys
- each space picks its own local model on the settings page, starting from the one in `.env`

## Constraints & decisions
- one database per person, not an owner column, so no query can forget to filter
- the file and key come from the login, never its place in the list, so reordering is harmless
- a login in both lists stops the start, since either choice could show the wrong data
- the main space enrolls only from the terminal, because it already holds data
- `/api/plaid` and `/api/setup/` stay outside `/api/link/`, which plaid's script can reach
- one sync and one csv at a time across all spaces, or memory could run out
- whoever has root can read every space. the first visit says so

_Updated: 2026-12-27_
