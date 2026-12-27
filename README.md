# sprout

Your own bank and card accounts in one place, read-only, on your own machine. One Rust binary and one encrypted SQLite file per person, fed by Plaid.

![The dashboard: net worth, money in and out, spending against last month, and a pie of where it went](docs/screenshots/dashboard.png)

- **See every account together:** balances, net worth, and what came in and went out each month.
- **Count spending once:** paying a card from checking is matched up, not counted twice.
- **Set limits:** choose a monthly limit for any group or category, and get a warning before you pass it.
- **Look ahead:** see where your net worth could go, and compare plans like stopping work at 58 or 65.
- **Save toward something:** split a savings account between goals and watch each one fill up.
- **Fix what's unclear:** a short list shows what needs a category or a second look.
- **Keep it yours:** the database is encrypted and stays on your server. Sprout can't move money.
- **Run it on very little:** it fits a server with less than 1 GB of RAM.

## Screenshots

All of these show the built-in demo's made-up data.

**Cash flow:** where each month's money went, and what you set aside.

![Cash flow: income splitting into savings, spending groups and what was left over](docs/screenshots/cash-flow.png)

**Net worth:** cash, retirement, investments and debt, over time and as bars or a pie.

![Net worth: totals for each kind of account, a line over time and a pie of what it's made of](docs/screenshots/net-worth.png)

**Forecast:** where your net worth could go, with events like buying a home or stopping work, and plans to compare.

![Forecast: a line to age 90 with a lower and higher range, numbered events and a second plan behind it](docs/screenshots/forecast.png)

**Budget:** limits for the groups and categories you choose, with your own icons, and the bills that keep coming back.

![Budget: limits for each spending group next to a list of monthly bills](docs/screenshots/budget.png)

**Goals:** one savings account split between several goals.

![Goals: a savings account cut into three goals, each with its progress](docs/screenshots/goals.png)

**Loans:** what you owe lenders that can't be connected, and where each payment went.

![Loans: four student loans on one bill, with how each payment was split between them](docs/screenshots/loans.png)

**Transactions:** search every month, filter by account, group, category, dates or amount, and sort by date, size or name.

![Transactions: a searchable list with a category for each purchase](docs/screenshots/transactions.png)

**Accounts:** balances, and which banks need a new sign-in.

![Accounts: three banks, one asking for a new sign-in](docs/screenshots/accounts.png)

**Local AI:** ask about your spending, and see what the model sorted. This page is in the side bar only while your Ollama server answers.

![Local AI: a question about food answered with a total for each month](docs/screenshots/local-ai.png)

**Settings:** themes, and the connection to your Ollama server.

![Settings: light or dark, four color themes, and the address and model of an Ollama server](docs/screenshots/settings.png)

**Your own layout:** press "Edit layout" on a page to drag its cards, change their width or hide them.

![Editing the dashboard: each card has a grip to drag it by, a width and a button to hide it](docs/screenshots/edit-layout.png)

**Dark mode and phones:** light or dark follows your device until you choose one in Settings. There are four color themes there too. Drag the pages in the side bar into the order you like. On a phone, hold one for a moment first. Each device keeps its own theme, page order and card layout.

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

Sign in with your email and a code from your authenticator app. Your email is the Tailscale login your account was set up with.

Any device on an allowed Tailscale login can sign in to any account, so a shared tablet or a borrowed laptop works. Other devices can't open the page at all. A session works only on devices of the Tailscale login it began on. You're signed out after an hour without use, or 12 hours in total.

- **New or lost phone:** run `sprout enroll` again as above. The old phone's codes and every open session stop working.
- **Too many wrong codes:** after 5 in a row for one account, from any device, you wait 15 minutes, and longer each time after that. `sudo docker compose exec sprout sprout unlock <login>` ends the wait.
- **Good codes refused:** check the server's clock with `timedatectl`. Codes depend on the time.

## Adding family members

Each person can have a private space on the same server, with their own database, Plaid account and authenticator. There's no combined view, and money sent between you isn't matched up.

1. Add them to your tailnet, so they have a Tailscale login and can open the app's address.
2. Add that login to `SEPARATE_LOGINS` in `.env`, then run `sudo docker compose up -d`.
3. They open the app on their own device, not a shared one, and scan the QR code it shows. You don't need to be there.
4. They enter the keys of their own Plaid account, and connect a bank. The app shows the redirect address to allow in Plaid's dashboard. Their keys must be for the same `PLAID_ENV` as yours.

Good to know:

- **You could still read their data.** The app keeps people apart, but anyone with root on the server has the key to every file. Tell them before they connect a bank.
- **Shared devices are fine.** Everyone signs in with their own email. Sign out when you're done, or the next person sees your accounts until the hour is up.
- **Until they set up their authenticator,** their Tailscale login alone can claim the space. It's empty then. If someone else got there first, `sprout enroll <login>` takes it back.
- **New phone:** they move their sign-in on the Accounts page. For a lost phone, run `sprout enroll <login>` on the server.
- **Sharing instead:** people in `ALLOWED_LOGINS` all see the same accounts, the main ones. Moving someone from there to `SEPARATE_LOGINS` starts them with an empty space.
- **Removing someone:** have them disconnect their banks first, then take their login out of the list. Their file stays in `/data` until you delete it. The log says which file is whose each time Sprout starts.

There can be up to 8 separate spaces.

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

## Forecast

The Forecast page plays your money out year by year, in today's dollars. It starts from your real balances and your last 12 full months of income and spending, or fewer if that's all there is.

- **Setting it up:** press "Plan settings" and enter the year you were born, so it can run to an age. Change the growth, inflation and tax rates there too. Leave income and living costs empty to follow your accounts, or type your own.
- **Accounts:** the Accounts tab has a tick for each account. Untick one to leave it out of every plan. Nothing outside the page changes. Income and spending still cover the whole household.
- **Events:** add when work stops, a career break, buying a home, or any amount in or out, once or every year. For one of two earners, enter their share of the income. Add Social Security as yearly money in. If buying a home ends your rent, add the rent as yearly money in.
- **Comparing:** press "Copy this plan" and change the copy. You can have four, and the chart shows them all.
- **Pay that never reaches your bank:** a 401(k) contribution doesn't show in your accounts, so type it in Plan settings.
- **Loans:** each is paid down with the payments Sprout has seen, and then the payments stop. Banks don't report the rate, so set one in Plan settings. A loan with no payments stays the same size.
- **Once an event's year is over:** it no longer changes the plan, because your real balances and spending already show it.

It's an estimate. Tax is one flat rate on money taken from retirement accounts, without brackets or early-withdrawal penalties. The shaded part shows growth 2 points lower and higher, not the best and worst that could happen.

## Accounts that can't be connected

Plaid doesn't support every place. HealthEquity, for one, can answer "Connectivity not supported". Press **Add by hand** on the Accounts page instead. It doesn't use a Plaid connection.

- **What to enter:** a name, what kind of account it is, and its balance with the day it was true.
- **Keeping it current:** it never syncs, so press "Update" now and then. The page shows how old each balance is.
- **Each month:** list what comes and goes, like a $150 contribution on the 15th and a -$1 fee on the 8th, and Sprout applies them by itself. The day can also be counted from the end, like "Last day" or "3rd to last". Interest can be a rate a year on this balance. A fee can be a rate a month on another account, like -0.03% of the HSA money you have at Schwab. Choose the account under "Where it's invested" and the fee is filled in for you. If you have one other HSA connected, it's already chosen. Both go by the average balance of the month that just ended, and the page shows what each came to last time. It's an estimate, counted from the newest balance you typed, so a new balance corrects it. Changed amounts also count from that day, so type the current balance along with them.
- **Older balances:** enter one with an earlier date to fill in the past. Until you do, your net worth line starts at the first balance you entered.
- **In your totals:** it counts toward net worth and can hold a savings goal. It has no transactions, so it never changes your spending.

**HealthEquity's balance only:** Plaid can't list its transactions, but may be able to read the balance. Press "Add by hand", then "connect just its balance", and search for "Health Equity". Plaid won't share a balance alone, so it will also ask to share your name and contact details. Sprout never fetches those. It uses one of your 10 Plaid connections, and it may fail, because HealthEquity uses passkeys. If it works, remove the account you added by hand, or your HSA counts twice.

## Student loans and other debts

Some lenders can't be connected. Federal student loan servicers like MOHELA usually block it. Add those yourself with **Add a loan** on the Loans page. It doesn't use a Plaid connection.

- **Balance:** copy it from your lender's site, with the day it was true. Update it now and then, because everything after that day is an estimate.
- **Several loans on one bill:** press "Add another loan on this bill" and give each its own balance and rate. Each payment is split between them by what each still owes, and "How each payment was split" on the page lists what each got. The dialog shows the split as soon as you pick the payment. If your lender splits it another way, type its amounts under "How it gets split" in the dialog. Every payment is then divided in those proportions.
- **Payments:** pick the payments that go to it, like "MOHELA" from your checking account. Each one that settles after that day lowers the balance at the next sync. It has to have been paid at least once to be on the list.
- **Interest:** enter a yearly rate and Sprout adds simple interest each day. Leave it empty if none is building up.
- **In your totals:** what you owe comes off your net worth. A linked payment counts as spending once, under Bills, even if your bank calls it a transfer.

## Budget and trends

- **Limits:** on the Budget page, press "Add a limit" and pick a whole group, like Food, or one category, like Coffee. Groups without a limit are folded away below. Press an icon to change it. Sprout warns you when you're heading past it, and the dashboard says when you're over.
- **Bills:** anything charged three times about a month apart is listed with its next date, and marked if it doesn't arrive.
- **Trends:** the Cash flow page compares the last 3, 6 or 12 months, with spending in the colors of its groups. Once there's enough history, it also compares this year with the same dates last year.

## Beyond income

When a month needed more money than came in, the picture on the Cash flow page adds a "Beyond income" source to make up the difference. It's what you spent plus what you moved to savings, less your income. A line under the picture says which of these caused it:

- **You spent more than came in.** The rest came from money you already had, or is on a card you haven't paid yet.
- **You saved more than was left.** You didn't overspend. Part of what you moved to savings was already in checking.
- **Some deposits aren't counted.** Sprout doesn't call a deposit income until it knows what it is. The page says how much is waiting, and filing it as Income shrinks the gap.

Early in a month it's often there only because pay hasn't arrived yet.

## Money set aside in savings

The Cash flow page shows what you moved into savings each month, and which account got it. It isn't counted as spending.

- **Account type:** Sprout goes by what your bank calls the account. If that's wrong, choose another under its name on the Accounts page: Checking or Savings for cash, and Retirement, Investments or Health savings for the rest. Past months update too.
- **What counts:** transfers into a savings account, less transfers back out. Moving money between two savings accounts changes nothing.
- **Pay sent straight to savings:** file it as Income. It then counts as income and as set aside, both at once. Interest works the same way.
- **Savings at a bank that isn't connected:** file the transfer as "To or from savings" and it shows as "Other savings".

## Savings goals

Add a goal on the Goals page: a name, an amount, a date if you have one, and where the money is.

- **Split one account:** give each goal a set amount, like $2,000 of your savings for a trip. A goal can also take from several accounts.
- **All that's left:** leave the amount empty and the goal gets whatever the others haven't taken, so new deposits and interest go there. One goal per account can do this. Without one, the page shows what isn't set aside yet.
- **Pace:** a goal with all that's left also shows how fast it grows, after four weeks of balances. With a date set, any goal shows how much a month it needs.

This only labels your money. Nothing moves at the bank, and a set amount changes only when you change it.

## Needs a look

This page lists what Sprout can't sort by itself. To file several at once, tick them, or "Select all", then press "Choose category". Possible transfers between two accounts are asked about one by one.

## Transfers

- **To other people:** Venmo, Zelle, wires and the like go in the Transfers group. It counts as spending and can have a limit, like Food or Bills. Banks can't say who the money went to, so Sprout asks: press "I paid someone", or choose a category.
- **Between your own accounts:** these never count as spending. Each one says where the money came from and where it went, like "From Checking 1234 to Savings 5678", and names the banks when they differ. The two halves show as one line with the amount. If the other half hasn't been found, it says "another account". Most are matched up by themselves. When you file one, you can also say it went to savings, to investments or to a card.
- **Paying a loan at a connected bank:** the payment counts once, as spending, from the account it left. The loan's own side says "Not counted". Sprout pairs the two by amount and date, even if your bank calls the payment a transfer.

## Changing how something is filed

- **Changing your mind:** file it again. If it was half of a transfer, the match comes back.
- **"Always do this for…"** covers that merchant's past and future transactions. Ones you filed one by one before keep their choice, and Sprout asks whether to change those too. Matched transfers stay transfers, and "Income" only covers money coming in.
- **Finding things:** the Transactions page can also list only income, or only your own money moving. The date and amount filters there take a range, and dates replace the month. "At least" and "At most" go by size, so refunds and money in are found too.

## Your own categories

When nothing fits, choose "New category…" while filing a purchase, or add one on the Budget page. Each goes inside a group, and counts toward that group's total and limit. You can also add a whole group beside Shopping and Bills, which counts as spending or as money in. Put a category under "Money in" and it counts as income, or under "My own money moving" and it's never counted. "Other" is there for things that belong nowhere else. Removing one puts its purchases back to how they were sorted before. A group takes its categories with it.

Each can have its own icon: one of the drawings, an emoji or two letters. Groups you add have a color too.

## Local AI (optional)

Open Settings, enter the address of an Ollama server on your own network, like `http://100.64.0.5:11434`, and press Connect. You can also set `OLLAMA_URL` in `.env`. It does three jobs:

- **Sorts merchants** Plaid couldn't place or wasn't sure about. You keep or change each guess, and your choices teach it.
- **Summarizes the month** in one sentence above facts Sprout worked out itself.
- **Reads questions** like "coffee since October" and turns them into a search.

The Local AI page appears in the side bar while the server answers, and goes away when it doesn't.

The model never supplies a number: every figure comes from the database. A guess can only move spending between groups. It can't mark something as a transfer or as income, so it can't change your totals. Sprout refuses addresses outside your network and Ollama's cloud models. If Ollama is off, everything else keeps working.

Settings says whether Sprout can reach it. If it can't, Ollama may be listening only to its own machine: set `OLLAMA_HOST=0.0.0.0` there. `localhost` won't work, because inside the container that means the container itself. To check by hand:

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
| `ALLOWED_LOGINS` | Tailscale logins that share the main accounts, separated by commas |
| `SEPARATE_LOGINS` | Tailscale logins that each get a private space, separated by commas. Can be empty |
| `PLAID_ENV`, `PLAID_CLIENT_ID`, `PLAID_SECRET` | Plaid access for the main accounts. `PLAID_ENV` applies to everyone |
| `SYNC_TIME`, `TZ` | when the nightly sync runs |
| `OLLAMA_URL`, `OLLAMA_MODEL` | the local model, unless you chose another one in Settings or turned it off there |

After changing `.env`, run `sudo docker compose up -d`.

## Change the groups

You can add groups on the Budget page. To change the built-in ones, edit `GROUPS` in `src/categories.rs`, and `from_plaid` below it for what lands where. A test checks that every Plaid category still maps to a real one. A new group shows in grey with a plain icon until you give it a colour in `web/style.css` (`--home` and `.tint-home` show how) and an icon in `web/icons.js`.

## Develop

```bash
sudo apt install libsqlcipher-dev sqlcipher libssl-dev qrencode curl python3-pytest
cargo test
cargo build --release && python3 -m pytest tests
```

`CLAUDE.md` lists the limits and rules a change has to respect.

There are no crates: SQLCipher and OpenSSL are called directly, and HTTPS goes through `curl`.
