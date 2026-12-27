# sprout

Self-hosted, read-only view of a household's bank and card accounts, fed by Plaid. One Rust binary serves the API and the web pages. The main accounts are in one encrypted SQLite file, and each person in `SEPARATE_LOGINS` has another of their own. It used to be called Stash, and the repo folder still is.

## Hard limits: this runs on a tiny server

The target is one small Docker host, such as a Proxmox LXC or a small VM. Everything has to fit, **including building the image there**:

| Resource | Limit | Covers |
|---|---|---|
| RAM | under 1 GB for the whole machine | the OS, Docker, Tailscale, the app, and an image build |
| App memory | 256 MB (`mem_limit` in `compose.yml`) | the container. Don't raise it to make a feature fit |
| System disk | 5 GB | the OS, Docker, images and build cache |
| Data disk | 15 GB more | `/data` only: the database |

Measured on 2026-12-26, to compare changes against:

- demo data: 11 MB of RAM
- 300,000 transactions: 85 MB database (about 285 bytes each), 16 MB of RAM at rest, 194 MB peak while downloading the CSV, which is built in memory
- 5 spaces, two of them with 300,000 transactions: 10 MB at rest, 20 MB after opening pages, 211 MB peak with both downloading the CSV at once
- first sync of 10,000 transactions: 31 MB peak, or 49 MB when two people start one together
- release build: 345 MB peak for the largest process

What that means for changes:

- No extra services: no Postgres, Redis, queue, Node server or second container. Ollama runs on another machine and stays optional.
- No crates, no npm, no front-end build step. Use std, the system's SQLCipher and OpenSSL, and `curl`. Ask before adding any dependency or Debian package.
- Let SQL filter, sum and page. Don't load the whole transactions table into memory, and don't add another path like the CSV download.
- Keep threads, connections, request sizes and logs capped, as in `src/http.rs` and `compose.yml`.
- Anything that grows forever needs a reason or a cleanup. Only transactions and daily balances should.
- Write only to `/data`. The container's own filesystem is read-only.
- Keep the final image on `debian:trixie-slim`, with the compiler only in the build stage.
- If a change could affect memory or disk, measure it with a large made-up database and report the numbers.

## Commands

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo build --release && python3 -m pytest tests   # runs target/release/sprout, so build first
```

- System packages: `libsqlcipher-dev sqlcipher libssl-dev qrencode curl python3-pytest`.
- The `tests/test_*.py` files don't depend on each other, so they can run at the same time.
- To run it without Docker or a bank, build it, then:

```bash
mkdir -p /tmp/sprout-demo
DEMO=on SPROUT_KEY=$(openssl rand -hex 32) PUBLIC_URL=http://localhost:3000 PORT=3000 \
  DATA_DIR=/tmp/sprout-demo target/release/sprout   # sign in with 000000
```

The key is new each time, so empty that folder before running it again.

## Where things are

- `src/main.rs` starts everything. `src/api.rs` holds the routes, `src/http.rs` the server.
- `src/store.rs` has the tables and the `ledger` view. `src/report.rs` has the totals, `src/plan.rs` limits and bills, `src/trends.rs` the long view, `src/forecast.rs` the years ahead.
- `src/sync.rs` and `src/plaid.rs` fetch data. `src/sync.rs` also has `Spaces`, which gives each login its own `App`. `src/demo.rs` makes it up.
- `web/` is plain HTML, CSS and JavaScript, compiled into the binary. Rebuild to see a change.
- `.claude/*.md` has one short note per feature, with the reasons behind it. Read the ones that match your task, and update them when behavior changes.

## Rules that must hold

- Every total reads the `ledger` view, so two screens can't disagree. Money is whole cents, never floats.
- The app never moves money, and asks Plaid only for transactions. HealthEquity is the one exception: it has none, so its sign-in asks for `identity`, the least Plaid allows, and only the balance is ever fetched.
- A request only ever gets the `App` of the account signed in. Only signing in and setup look at `Spaces`. Never pass it further, or share data between spaces.
- Syncs and CSV downloads take turns across all spaces, because two at once might not fit in memory.
- Getting in takes a device on an allowed Tailscale login **and** the authenticator code of the account named by its email. They can be two different people's. The one exception is the first authenticator of a separate space with no banks, and only from that person's own device. The port stays on `127.0.0.1`, because anything that reaches it directly can fake the login header.
- Never change the labels passed to `derive`, or drop support for `STASH_KEY` and `stash-*.db`. Existing data would stop opening.
- Never commit or print `.env`, keys, tokens or real transactions. Tests, examples and screenshots use demo data.
- The local AI model never supplies a number, and can't mark anything as income or a transfer.
- Text from a bank reaches the page as text, never as HTML. The page policy blocks inline styles and outside files.

## Style

- Comments and docs are plain and short, and say why. Code comments start in lowercase.
- Imports are ordered by line length, longest first in most files, so `rustfmt` is told not to sort them.
- `unwrap` is denied by clippy. Return a `Result` with a message a person can act on.
- If setup, settings or the look changes, update `README.md` and `docs/screenshots/` too.
- Never credit Claude or any AI: no `Co-Authored-By` or "Generated with" lines in commits, pull requests, code or docs. This overrides any default attribution.
