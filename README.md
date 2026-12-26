# stash

Your own bank and card accounts in one place, read-only, on your own machine. One Rust binary and one encrypted SQLite file, fed by Plaid.

## Set up

Needs a Debian VM with Docker, `openssl` and Tailscale already joined to your tailnet.

```bash
./setup.sh
sudo docker compose up -d --build
sudo docker compose logs -f
sudo tailscale serve --bg 3000
```

Then set up your sign-in. This shows a QR code for Microsoft Authenticator (Add account, then Other account):

```bash
sudo docker compose exec stash stash enroll <your tailscale login>
```

In Plaid's dashboard, allow `https://<name>.<tailnet>.ts.net/connect` as a redirect URI. Then open the app and connect one bank.

To rehearse with fake banks, answer `sandbox` in setup and use Plaid's sandbox secret. Sign in with `user_good` / `pass_good`. Sandbox data goes in its own database file.

## Try it with made-up data

Answer `demo` in `./setup.sh`, then run `sudo docker compose up -d --build`. No Plaid or Tailscale needed. Open <http://localhost:3000> and sign in with `000000`. If Docker is on another machine, run `ssh -L 3000:localhost:3000 <machine>` on yours first.

The demo has its own login and database, and never contacts Plaid. To move on to real accounts, delete `.env` and run `./setup.sh` again. **Only do that while `.env` is still the demo's**, because a real one holds the key to your data.

`DEMO=on` in a real `.env` also works. Your real data is untouched, and comes back with `DEMO=off`.

## Signing in

It takes both an allowed Tailscale login and a code from your authenticator app. You're signed out after an hour without use, or 12 hours in total.

- **New or lost phone:** run `stash enroll` again as above. The old phone's codes and every open session stop working.
- **Too many wrong codes:** after 5 in a row you wait 15 minutes, and longer each time after that. `sudo docker compose exec stash stash unlock <login>` ends the wait.
- **Good codes refused:** check the server's clock with `timedatectl`. Codes depend on the time.

## Keeping it safe

- **Back up `.env` somewhere safe.** The database can't be opened without `STASH_KEY`. Lose it and all your history is gone.
- Anyone with root on the server can read both the key and the data. Encrypt its disk, and keep the server to yourself.
- Turn on [device approval](https://tailscale.com/kb/1099/device-approval) in Tailscale, so a new device can't join by itself.
- A downloaded CSV isn't encrypted.

## Local AI (optional)

Point `OLLAMA_URL` at an Ollama server on your own network. It does three jobs:

- **Sorts merchants** Plaid couldn't place or wasn't sure about. You keep or change each guess, and your choices teach it.
- **Summarizes the month** in one sentence above facts Stash worked out itself.
- **Reads questions** like "coffee since October" and turns them into a search.

The model never supplies a number: every figure comes from the database. A guess can only move spending between groups. It can't mark something as a transfer or as income, so it can't change your totals. Stash refuses addresses outside your network and Ollama's cloud models. If Ollama is off, everything else keeps working.

Check that the container can reach it:

```bash
sudo docker compose exec stash curl -s http://<ollama address>:11434/api/version
```

## Settings (`.env`)

| Name | Meaning |
|---|---|
| `DEMO` | `on` shows made-up data instead of your accounts. `off` if left out |
| `STASH_KEY` | encrypts everything stored. Lose it and all your history is gone |
| `PUBLIC_URL` | the app's address |
| `ALLOWED_LOGINS` | Tailscale logins that may use it, separated by commas |
| `PLAID_ENV`, `PLAID_CLIENT_ID`, `PLAID_SECRET` | Plaid access |
| `SYNC_TIME`, `TZ` | when the nightly sync runs |
| `OLLAMA_URL`, `OLLAMA_MODEL` | the local model. Leave the address empty to turn AI off |

After changing `.env`, run `sudo docker compose up -d`.

## Change the groups

Edit `GROUPS` in `src/categories.rs`, and `from_plaid` below it for what lands where. A test checks that every Plaid category still maps to a real one.

## Develop

```bash
sudo apt install libsqlcipher-dev sqlcipher libssl-dev qrencode curl python3-pytest
cargo test
cargo build --release && python3 -m pytest tests
```

There are no crates: SQLCipher and OpenSSL are called directly, and HTTPS goes through `curl`.
