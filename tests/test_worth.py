"""checks the net worth page: how accounts are sorted, added up and followed over time."""
from fake_plaid import account
from test_app import App, app
from typing import Any


def invest(app: App) -> None:
    """connects a bank that mislabels one account, next to a checking account and a card."""
    app.plaid.accounts["investbank"] = [
        account("main", "Main", "2629", "investment", "brokerage", 2000),
        account("roth", "Roth IRA", "1741", "investment", "roth", 3000),
        account("plan", "UNIVERSITY 457(B) PLAN", "0062", "investment", "brokerage", 500.25),
        account("hsa", "HSA", "3994", "investment", "hsa", 100)]
    app.connect("investbank", ["2629", "1741", "0062", "3994"])
    app.connect("checkingbank", ["1111", "2222"])
    app.connect("visabank", ["3333"])


def past(app: App, days_ago: int, **balances: int) -> None:
    """records older balances, in cents."""
    values = ", ".join(f"('{key}', (SELECT MAX(day) FROM balances) - {days_ago}, {cents})" for key, cents in balances.items())
    app.sql(f"INSERT INTO balances VALUES {values}")


def kinds(data: Any) -> dict[str, int]:
    """each kind's total."""
    return {kind["slug"]: kind["total"] for kind in data["kinds"]}


def test_kinds_add_up_to_net_worth(app: App) -> None:
    """every account lands in one kind, and the total matches the dashboard."""
    invest(app)
    data = app.get("/api/worth")
    assert kinds(data) == {"cash": 500010, "retire": 350025, "invest": 200000, "health": 10000, "owed": 60055}
    assert data["total"] == app.get("/api/home")["net_worth"] == 999980
    retire = app.get("/api/worth?view=retire")
    assert (retire["total"], [a["name"] for a in retire["accounts"]]) == (350025, ["Roth IRA", "UNIVERSITY 457(B) PLAN"])
    assert app.get("/api/worth?view=owed")["total"] == 60055
    # one balance is no history
    assert [day["total"] for day in data["days"]] == [999980]


def test_you_can_say_what_an_account_is_for(app: App) -> None:
    """a healthcare plan with retirement in its name moves to health savings, also after a sync."""
    app.plaid.accounts["investbank"] = [account("care", "UNIV RETIREMENT HEALTHCARE SAVINGS PL", "1035", "investment", "brokerage", 1436.31)]
    app.connect("investbank", ["1035"])
    app.connect("checkingbank", ["1111", "2222"])
    past(app, 10, care=100000, chk=0, sav=0)
    assert kinds(app.get("/api/worth"))["retire"] == 143631
    choose = lambda name, kind, expect=200: app.post("/api/account/type", {"account": name, "type": kind}, expect=expect)
    choose("care", "hsa")
    app.post("/api/sync", {})
    assert kinds(app.get("/api/worth")) == {"cash": 500010, "health": 143631}
    # the past moves along
    assert app.get("/api/worth?view=health")["days"][0]["total"] == 100000
    assert {a["id"]: a["kind"] for a in app.get("/api/forecast")["accounts"]}["care"] == "health"
    # each sort of account only takes a type that fits it
    choose("care", "savings", 404)
    choose("chk", "hsa", 404)
    choose("care", "nonsense", 400)
    choose("care", None)
    assert kinds(app.get("/api/worth"))["retire"] == 143631


def test_only_kinds_you_have_are_offered(app: App) -> None:
    """choices follow the connected banks, and an old link still opens after one is gone."""
    assert app.get("/api/worth")["kinds"] == []
    app.connect("visabank", ["3333"])
    assert kinds(app.get("/api/worth")) == {"owed": 60055}
    app.plaid.accounts["investbank"] = [account("roth", "Roth IRA", "1741", "investment", "roth", 3000)]
    app.connect("investbank", ["1741"])
    assert set(kinds(app.get("/api/worth"))) == {"retire", "owed"}
    app.post("/api/disconnect", {"bank": "investbank"})
    data = app.get("/api/worth?view=retire&range=nope")
    assert (data["view"], kinds(data)) == (None, {"owed": 60055})
    assert data["total"] == app.get("/api/home")["net_worth"] == -60055


def test_line_starts_once_every_account_is_known(app: App) -> None:
    """an account added later must not look like a gain."""
    invest(app)
    past(app, 10, roth=250000)
    past(app, 4, plan=50000)
    line = app.get("/api/worth?view=retire")
    # the older balance carries forward until there is a newer one
    assert [day["total"] for day in line["days"]] == [300000, 300000, 300000, 300000, 350025]
    assert {a["name"]: a["before"] for a in line["accounts"]} == {"Roth IRA": 250000, "UNIVERSITY 457(B) PLAN": 50000}
    # the others have only today
    assert len(app.get("/api/worth")["days"]) == 1


def test_long_history_stays_small(app: App) -> None:
    """years of balances come back as a limited number of points, cut to the chosen range."""
    invest(app)
    past(app, 2000, main=100000)
    past(app, 200, main=150000)
    everything = app.get("/api/worth?view=invest&range=all")["days"]
    assert (len(everything), everything[0]["total"], everything[-1]["total"]) == (61, 100000, 200000)
    assert app.get("/api/worth?view=invest")["days"][0]["total"] == 100000
    assert app.get("/api/worth?view=invest&range=3m")["days"][0]["total"] == 150000
