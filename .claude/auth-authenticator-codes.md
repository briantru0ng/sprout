# auth-authenticator-codes

## Purpose
asks for a code from microsoft authenticator on top of the tailscale login.

## Where it lives
- `src/totp.rs`: the codes themselves
- `src/session.rs`: signing in, sessions, waiting after wrong codes, `enroll` and `unlock`
- `src/api.rs`: `enter` signs in, `private` checks the session, `set_cookie`
- `web/app.js`: `lock` clears the screen and asks for a code, inside `door`
- `tests/authenticator.py`, `tests/test_auth.py`: coverage

## Behavior
- `sprout enroll <login>` in the container shows a qr code and saves only after a code works
- a code works once, within one 30-second step either side
- 5 wrong codes in a row start a 15 minute wait, which doubles up to a day
- sessions end after 1 idle hour or 12 hours, and belong to one login
- a separate space sets up its own authenticator in the browser, see `family-spaces.md`

## Constraints & decisions
- codes, not passkeys: microsoft authenticator seems to keep passkeys only for microsoft
  work and school accounts
- enrolling is terminal-only, so nothing on the web can add a way in
- sha-1, 6 digits and 30 seconds are what the app assumes. don't change them
- only a hash of the session token is stored

_Updated: 2026-12-26_
