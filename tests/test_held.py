"""checks accounts entered by hand, for places plaid can't reach."""
from test_app import App, app, both
from datetime import timedelta
from fake_plaid import TODAY, account
from typing import Any
from time import sleep


def hsa(days_ago: int = 0, **changes: Any) -> dict[str, Any]:
    """a complete account to send."""
    day = (TODAY - timedelta(days=days_ago)).isoformat()
    return {"id": "", "name": "HealthEquity", "kind": "health", "balance": 250000, "as_of": day, **changes}


def only(app: App) -> Any:
    """the one account entered by hand."""
    [found] = [a for a in app.get("/api/accounts")["accounts"] if a["bank"] == "manual"]
    return found


def test_counts_like_any_account(app: App) -> None:
    """it adds to net worth under its kind, can hold a goal, and isn't a bank connection."""
    both(app)
    before = app.get("/api/home")["net_worth"]
    app.post("/api/account", hsa())
    worth = app.get("/api/worth")
    assert app.get("/api/home")["net_worth"] == worth["total"] == before + 250000
    assert {kind["slug"]: kind["total"] for kind in worth["kinds"]}["health"] == 250000
    data = app.get("/api/accounts")
    assert (len(data["banks"]), len(data["accounts"])) == (2, 4)
    assert app.post("/api/sync", {}) == {"updated": 2, "failed": 0}
    assert only(app)["balance"] == 250000
    app.post("/api/disconnect", {"bank": "manual"}, 404)
    goal = {"name": "Surgery", "target": 500000, "by": None, "parts": [{"account": only(app)["id"], "amount": 100000}]}
    app.post("/api/goal", goal)
    assert app.get("/api/goals")["goals"][0]["saved"] == 100000
    app.post("/api/account/remove", {"id": only(app)["id"]})
    assert app.get("/api/home")["net_worth"] == before
    assert app.get("/api/goals")["goals"][0]["saved"] == 0


def test_balances_over_time(app: App) -> None:
    """the newest day wins, an older one only fills in the past, and a rename changes neither."""
    app.post("/api/account", hsa(10))
    key = only(app)["id"]
    app.post("/api/account", hsa(2, id=key, balance=300000))
    app.post("/api/account", hsa(20, id=key, balance=100000))
    app.post("/api/account", hsa(0, id=key, name="My HSA", balance=None))
    found = only(app)
    assert (found["name"], found["balance"], found["as_of"]) == ("My HSA", 300000, (TODAY - timedelta(days=2)).isoformat())
    days = [day["total"] for day in app.get("/api/worth?view=health")["days"]]
    assert (len(days), days[0], days[10], days[17], days[18], days[20]) == (21, 100000, 250000, 250000, 300000, 300000)
    # typing the same day again fixes a mistake
    app.post("/api/account", hsa(2, id=key, balance=310000))
    assert only(app)["balance"] == 310000


def test_every_kind_is_sorted(app: App) -> None:
    """each choice lands under its own heading on the net worth page."""
    kinds = ["cash", "retire", "invest", "health", "other"]
    for kind in kinds:
        app.post("/api/account", hsa(name="Mine", kind=kind))
    assert [kind["slug"] for kind in app.get("/api/worth")["kinds"]] == kinds


def test_monthly_changes(app: App) -> None:
    """money and fees arrive on their day, survives a sync, and starts over from a new balance."""
    first = TODAY.replace(day=1)
    start = (first - timedelta(days=1)).replace(day=1)
    monthly = [{"name": "Pay", "amount": 15100, "day": 1}, {"name": "Fee", "amount": -100, "day": 1}]
    app.post("/api/account", hsa((TODAY - start).days, monthly=monthly))
    found = only(app)
    # the one due on the day of the balance is in it already, so only this month's counts
    assert (found["balance"], found["entered"], found["monthly"]) == (265000, 250000, [one | {"rate": None, "of": None} for one in monthly])
    assert found["as_of"] == start.isoformat()
    app.post("/api/sync", {})
    assert only(app)["balance"] == app.get("/api/home")["net_worth"] == 265000
    assert app.sql("SELECT balance FROM balances ORDER BY day") == [(250000,), (265000,)]
    # a rename keeps the day and the estimate, and a new balance takes over from it
    key = found["id"]
    app.post("/api/account", hsa(id=key, name="Mine", balance=None, monthly=monthly))
    assert (only(app)["as_of"], only(app)["balance"]) == (start.isoformat(), 265000)
    app.post("/api/account", hsa(0, id=key, balance=270000, monthly=monthly))
    assert only(app)["balance"] == 270000
    app.post("/api/account", hsa(0, id=key, balance=None))
    assert (only(app)["monthly"], only(app)["balance"]) == ([], 270000)
    # a fee can't take it below nothing
    app.post("/api/account", hsa((TODAY - start).days, id=key, name="Mine"))
    app.post("/api/account", hsa((TODAY - start).days, name="Tiny", balance=50, monthly=monthly[1:]))
    [tiny] = [a for a in app.get("/api/accounts")["accounts"] if a["name"] == "Tiny"]
    assert tiny["balance"] == 0
    for bad in [{"amount": 0, "day": 1}, {"amount": 100}, {"amount": 100, "day": 32}, {"amount": 100, "day": 0}]:
        app.post("/api/account", hsa(monthly=[bad]), 400)
    app.post("/api/account", hsa(monthly=monthly * 6), 400)


def test_rates_go_by_the_month_before(app: App) -> None:
    """a fee follows another account's average balance, and interest this one's."""
    app.connect("checkingbank", ["1111", "2222"])
    first = TODAY.replace(day=1)
    start = (first - timedelta(days=1)).replace(day=1)
    length = (first - start).days
    # the other account doubles ten days into last month
    ago = (TODAY - start).days
    app.sql(f"""INSERT INTO balances VALUES ('sav', (SELECT MAX(day) FROM balances) - {ago}, 200000),
        ('sav', (SELECT MAX(day) FROM balances) - {ago - 10}, 400000)""")
    monthly = [{"name": "Fee", "rate": -30, "of": "sav", "day": 1}, {"name": "Interest", "rate": 1200, "of": None, "day": 1}]
    app.post("/api/account", hsa(ago, monthly=monthly))
    found = only(app)
    average = (200000 * 10 + 400000 * (length - 10)) / length
    fee, interest = round(average * 0.0003), round(250000 * 0.012 * length / 365)
    assert [one["amount"] for one in found["monthly"]] == [-fee, interest]
    assert found["balance"] == 250000 - fee + interest
    app.post("/api/sync", {})
    assert only(app)["balance"] == found["balance"]
    key = found["id"]
    for bad in [{"of": "visa"}, {"of": key}, {"of": "nope"}, {"rate": 0}, {"rate": 100001}, {"rate": "x"}]:
        app.post("/api/account", hsa(id=key, balance=None, monthly=[monthly[0] | bad]), 400)


def test_rates_reach_older_databases(app: App) -> None:
    """a database from before rates keeps its set amounts, and can take a rate."""
    app.post("/api/account", hsa(monthly=[{"name": "Fee", "amount": -100, "day": 1}]))
    app.stop()
    app.sql("ALTER TABLE held_monthly DROP COLUMN of_account; ALTER TABLE held_monthly DROP COLUMN rate")
    app.start()
    [kept] = only(app)["monthly"]
    assert (kept["amount"], kept["rate"]) == (-100, None)
    app.post("/api/account", hsa(id=only(app)["id"], balance=None, monthly=[{"rate": 100, "day": 31}]))
    assert only(app)["monthly"][0]["rate"] == 100


def test_days_counted_from_the_end(app: App) -> None:
    """the third day from the end follows the month's length, and is kept the way it was chosen."""
    first = TODAY.replace(day=1)
    start = (first - timedelta(days=1)).replace(day=1)
    monthly = [{"name": "Late", "amount": 500, "day": -3}, {"name": "Interest", "rate": 1200, "of": None, "day": -3}]
    app.post("/api/account", hsa((TODAY - start).days, monthly=monthly))
    assert [one["day"] for one in only(app)["monthly"]] == [-3, -3]
    rows = app.sql("SELECT balance FROM balances ORDER BY day")
    interest = round(250000 * 0.012 * (first - start).days / 365)
    # the interest is for the month it lands in
    assert abs(rows[1][0] - (250500 + interest)) <= 1
    [gap] = app.sql("SELECT (SELECT day FROM balances ORDER BY day LIMIT 1 OFFSET 1) - MIN(day) FROM balances")
    assert gap[0] == (first - start).days - 3
    for day in [0, -6]:
        app.post("/api/account", hsa(monthly=[{"amount": 100, "day": day}]), 400)


def test_healthequity_connects_for_its_balance(app: App) -> None:
    """it's asked for a live balance and never for transactions, and no other bank gets in that way."""
    app.plaid.accounts["health"] = [account("hsa", "HSA", "4444", "depository", "hsa", 1234.56)]
    finish = {"public_token": "public-health", "institution_id": "ins_133453", "name": "Health Equity", "masks": ["4444"]}
    app.post("/api/link/token", {"bank": "", "only": "balance"})
    assert app.plaid.requests[-1][1]["products"] == ["identity"]
    app.post("/api/link/finish", finish | {"institution_id": "ins_1"}, 400)
    assert app.plaid.requests[-1][0] == "/link/token/create"
    app.post("/api/link/finish", finish)
    for _ in range(100):
        if app.get("/api/accounts")["accounts"]:
            break
        sleep(0.05)
    app.plaid.accounts["health"][0]["balances"]["current"] = 1300
    assert app.post("/api/sync", {}) == {"updated": 1, "failed": 0}
    assert {kind["slug"]: kind["total"] for kind in app.get("/api/worth")["kinds"]} == {"health": 130000}
    assert app.get("/api/accounts")["banks"][0]["complete"]
    asked = {path for path, _ in app.plaid.requests}
    assert asked == {"/link/token/create", "/item/public_token/exchange", "/accounts/balance/get"}
    # everyone else is still asked for transactions only
    app.post("/api/link/token", {"bank": ""})
    assert app.plaid.requests[-1][1]["products"] == ["transactions"]


def test_refuses_nonsense(app: App) -> None:
    """bad input, a bank's own account, and loans are left alone."""
    both(app)
    for bad in [{"name": ""}, {"kind": "owed"}, {"balance": None}, {"balance": -1}, {"balance": 10**11}, {"as_of": "nope"}]:
        app.post("/api/account", hsa(**bad), 400)
    app.post("/api/account", hsa(-2), 400)
    app.post("/api/account", hsa(4000), 400)
    app.post("/api/account", hsa(id="chk"), 404)
    app.post("/api/account/remove", {"id": "chk"}, 404)
    app.post("/api/loan", {"id": "", "name": "Loan", "parts": [{"balance": 100}], "as_of": TODAY.isoformat(), "pays": None})
    [loan] = app.get("/api/loans")["loans"]
    app.post("/api/account/remove", {"id": loan["id"]}, 404)
    app.post("/api/account", hsa(id=loan["id"]), 404)
    # and removing a loan can't reach these
    app.post("/api/account", hsa())
    app.post("/api/loan/remove", {"id": only(app)["id"]})
    assert only(app)["name"] == "HealthEquity"
    for _ in range(19):
        app.post("/api/account", hsa())
    app.post("/api/account", hsa(), 409)
