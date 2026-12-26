# sprout

Your own bank and card accounts in one place, read-only, on your own machine. One Rust binary and one encrypted SQLite file, fed by Plaid.

![The dashboard: net worth, money in and out, spending against last month, and a pie of where it went](docs/screenshots/dashboard.png)

- **See every account together:** balances, net worth, and what came in and went out each month.
- **Count spending once:** paying a card from checking is matched up, not counted twice.
- **Set limits:** choose a monthly limit per group, and get a warning before you pass it.
- **Save toward something:** split a savings account between goals and watch each one fill up.
- **Fix what's unclear:** a short list shows what needs a category or a second look.
- **Keep it yours:** the database is encrypted and stays on your server. Sprout can't move money.
- **Run it on very little:** it fits a server with less than 1 GB of RAM.

## Screenshots

All of these show the built-in demo's made-up data.

**Cash flow:** where each month's money went.

![Cash flow: income splitting into spending groups and what was left over](docs/screenshots/cash-flow.png)

**Net worth:** cash, retirement, investments and debt, over time and as bars or a pie.

![Net worth: totals for each kind of account, a line over time and a pie of what it's made of](docs/screenshots/net-worth.png)

**Budget:** monthly limits, with a warning before you pass one, and the bills that keep coming back.

![Budget: limits for each spending group next to a list of monthly bills](docs/screenshots/budget.png)

**Goals:** one savings account split between several goals.

![Goals: a savings account cut into three goals, each with its progress](docs/screenshots/goals.png)

**Transactions:** search every month, or filter by account and group.

![Transactions: a searchable list with a category for each purchase](docs/screenshots/transactions.png)

**Accounts:** balances, which banks need a new sign-in, and loans you enter yourself.

![Accounts: three banks, one asking for a new sign-in, and a student loan entered by hand](docs/screenshots/accounts.png)

**Dark mode and phones:** light or dark follows your device until you press the button in the side bar.

<p>
  <img src="docs/screenshots/dashboard-dark.png" alt="The dashboard in dark mode" width="66%">
  <img src="docs/screenshots/phone.png" alt="The dashboard on a phone, with the pages along the bottom" width="22%">
</p>

## What it needs

| | Size | For |
|---|---|---|
| Memory | under 1 GB | the whole server. The app itself is capped at 256 MB |
| System disk | 5 GB | Debian, Docker and the app |
| Data disk | 15 GB | your transactions |

The data disk has plenty of room: 300,000 made-up transactions took 85 MB. Local AI needs its own, bigger machine.

Updates leave old build files behind. To clear them off the system disk (this affects everything Docker built on that server, not only Sprout):

```bash
sudo docker image prune -f && sudo docker builder prune -f
```

### On Proxmox

A small Debian VM is the simplest choice and keeps Docker better isolated. An LXC container is lighter. This makes one with the sizes above, run on the Proxmox host. Change the ID, template and storage names to yours:

```bash
pct create 120 local:vztmpl/<debian 13 template> --hostname sprout --unprivileged 1 \
  --features nesting=1,keyctl=1 --cores 2 --memory 960 --swap 512 \
  --rootfs local-lvm:5 --mp0 local-lvm:15,mp=/var/lib/docker/volumes,backup=1 \
  --dev0 /dev/net/tun --net0 name=eth0,bridge=vmbr0,ip=dhcp --onboot 1
```

- `mp0` is the data disk. It sits where Docker keeps its volumes, so nothing in `compose.yml` changes. Add it before the first start: mounting it over an existing install hides the data already there.
- `nesting` and `keyctl` let Docker run inside, and `dev0` lets Tailscale run.

## Set up

Needs a Debian VM or LXC container with Docker, `openssl` and Tailscale already joined to your tailnet.

```bash
./setup.sh
sudo docker compose up -d --build
sudo docker compose logs -f
sudo tailscale serve --bg 3000
```

Then set up your sign-in. This shows a QR code for Microsoft Authenticator (Add account, then Other account):

```bash
sudo docker compose exec sprout sprout enroll <your tailscale login>
```

In Plaid's dashboard, allow `https://<name>.<tailnet>.ts.net/connect` as a redirect URI. Then open the app and connect one bank.

To rehearse with fake banks, answer `sandbox` in setup and use Plaid's sandbox secret. Sign in with `user_good` / `pass_good`. Sandbox data goes in its own database file.

## Try it with made-up data

Answer `demo` in `./setup.sh`, then run `sudo docker compose up -d --build`. No Plaid or Tailscale needed. Open <http://localhost:3000> and sign in with `000000`. If Docker is on another machine, run `ssh -L 3000:localhost:3000 <machine>` on yours first.

The demo has its own login and database, and never contacts Plaid. To move on to real accounts, delete `.env` and run `./setup.sh` again. **Only do that while `.env` is still the demo's**, because a real one holds the key to your data.

`DEMO=on` in a real `.env` also works. Your real data is untouched, and comes back with `DEMO=off`.

## Signing in

It takes both an allowed Tailscale login and a code from your authenticator app. You're signed out after an hour without use, or 12 hours in total.

- **New or lost phone:** run `sprout enroll` again as above. The old phone's codes and every open session stop working.
- **Too many wrong codes:** after 5 in a row you wait 15 minutes, and longer each time after that. `sudo docker compose exec sprout sprout unlock <login>` ends the wait.
- **Good codes refused:** check the server's clock with `timedatectl`. Codes depend on the time.

## Keeping it safe

- **Back up `.env` somewhere safe.** The database can't be opened without `SPROUT_KEY`. Lose it and all your history is gone.
- Anyone with root on the server can read both the key and the data. Encrypt its disk, and keep the server to yourself.
- Turn on [device approval](https://tailscale.com/kb/1099/device-approval) in Tailscale, so a new device can't join by itself.
- A downloaded CSV isn't encrypted.

## Net worth

The Net worth page sorts your accounts into cash, retirement, investments, health savings and what you owe. Only the kinds you have show up.

- **Sorting:** it goes by the type your bank reports and the account's name, so a 457(b) that a bank calls "brokerage" still counts as retirement.
- **Over time:** Sprout saves each balance nightly, and banks don't share older ones. The line starts the day after you connect, and only covers days when every account shown had a balance.
- **Limits:** Sprout sees balances, not single stocks. A rise can be money you added as well as market growth.

## Student loans and other debts

Some lenders can't be connected. Federal student loan servicers like MOHELA usually block it. Add those yourself with **Add a loan** on the Accounts page. It doesn't use a Plaid connection.

- **Balance:** copy the total from your lender's site, with the day it was true. Update it now and then, because everything after that day is an estimate.
- **Payments:** pick the payments that go to it, like "MOHELA" from your checking account. Each one that settles after that day lowers the balance at the next sync. It has to have been paid at least once to be on the list.
- **Interest:** enter a yearly rate and Sprout adds simple interest each day. Leave it empty if none is building up. With several loans at different rates, enter each one, or the total with their average rate. A payment can go to only one of them.
- **In your totals:** what you owe comes off your net worth. A linked payment counts as spending once, under Bills, even if your bank calls it a transfer.

## Budget and trends

- **Limits:** on the Budget page, set the most you want to spend on a group each month. Sprout warns you when you're heading past it, and the dashboard says when you're over.
- **Bills:** anything charged three times about a month apart is listed with its next date, and marked if it doesn't arrive.
- **Trends:** the Cash flow page compares the last 12 months. Once there's enough history, it also compares this year with the same dates last year.

## Savings goals

Add a goal on the Goals page: a name, an amount, a date if you have one, and where the money is.

- **Split one account:** give each goal a set amount, like $2,000 of your savings for a trip. A goal can also take from several accounts.
- **All that's left:** leave the amount empty and the goal gets whatever the others haven't taken, so new deposits and interest go there. One goal per account can do this. Without one, the page shows what isn't set aside yet.
- **Pace:** a goal with all that's left also shows how fast it grows, after four weeks of balances. With a date set, any goal shows how much a month it needs.

This only labels your money. Nothing moves at the bank, and a set amount changes only when you change it.

## Your own categories

When nothing fits, choose "New category…" while filing a purchase, or add one on the Budget page. Each goes inside a group, and counts toward that group's total and limit. "Other" is there for things that belong nowhere else. Removing one puts its purchases back to how they were sorted before.

## Local AI (optional)

Point `OLLAMA_URL` at an Ollama server on your own network. It does three jobs:

- **Sorts merchants** Plaid couldn't place or wasn't sure about. You keep or change each guess, and your choices teach it.
- **Summarizes the month** in one sentence above facts Sprout worked out itself.
- **Reads questions** like "coffee since October" and turns them into a search.

The model never supplies a number: every figure comes from the database. A guess can only move spending between groups. It can't mark something as a transfer or as income, so it can't change your totals. Sprout refuses addresses outside your network and Ollama's cloud models. If Ollama is off, everything else keeps working.

Check that the container can reach it:

```bash
sudo docker compose exec sprout curl -s http://<ollama address>:11434/api/version
```

## Coming from Stash

Sprout used to be called Stash. Your `.env` and data keep working as they are: `STASH_KEY` is still read, and an existing database keeps its old file name. Start it once with `sudo docker compose up -d --build --remove-orphans`, which removes the old container so the new one can use its port. Keep the folder's name, because Docker finds your data by it. You'll need to sign in again.

## Settings (`.env`)

| Name | Meaning |
|---|---|
| `DEMO` | `on` shows made-up data instead of your accounts. `off` if left out |
| `SPROUT_KEY` | encrypts everything stored. Lose it and all your history is gone |
| `PUBLIC_URL` | the app's address |
| `ALLOWED_LOGINS` | Tailscale logins that may use it, separated by commas |
| `PLAID_ENV`, `PLAID_CLIENT_ID`, `PLAID_SECRET` | Plaid access |
| `SYNC_TIME`, `TZ` | when the nightly sync runs |
| `OLLAMA_URL`, `OLLAMA_MODEL` | the local model. Leave the address empty to turn AI off |

After changing `.env`, run `sudo docker compose up -d`.

## Change the groups

Edit `GROUPS` in `src/categories.rs`, and `from_plaid` below it for what lands where. A test checks that every Plaid category still maps to a real one. A new group shows in grey with a plain icon until you give it a colour in `web/style.css` (`--home` and `.tint-home` show how) and an icon in `web/icons.js`.

## Develop

```bash
sudo apt install libsqlcipher-dev sqlcipher libssl-dev qrencode curl python3-pytest
cargo test
cargo build --release && python3 -m pytest tests
```

`CLAUDE.md` lists the limits and rules a change has to respect.

There are no crates: SQLCipher and OpenSSL are called directly, and HTTPS goes through `curl`.
