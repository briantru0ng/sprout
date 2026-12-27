# web-access-control

## Purpose
makes sure people can read or change only their own space.

## Where it lives
- `src/api.rs`: `check`, `private` (everything that needs a session), the policy for `/connect`
- `src/http.rs`: the request parser and its limits, and `isolated`, the headers for all other pages
- `compose.yml`: publishes the port on localhost only

## Behavior
- tailscale serve adds `Tailscale-User-Login`, and it must be in `ALLOWED_LOGINS` or
  `SEPARATE_LOGINS`. it says whose device it is. the session decides which space the request gets
- the host must be `PUBLIC_URL`'s, and posts need its origin and a json body
- every `/api/` address except `/api/signin` and `/api/setup/` also needs a session, see `auth-authenticator-codes.md`
- pages themselves hold no data and load without a session. `/healthz` needs no login at all

## Constraints & decisions
- the login header is trustworthy only while the port stays on localhost, so never publish
  it wider. the session is what stops other programs on the server from forging it
- only `/connect` may load plaid's script. it shares our address, so its policy limits
  requests to `/api/link/`. never add anything there that returns financial data
- every other response needs the opener policy, errors included, or a window opened from
  `/connect` could be used to get around that limit
- a page made by tailscale itself, like its 502, lacks that header. we can't fix that here
- bank text is added to pages as text, never as html

_Updated: 2026-12-26_
