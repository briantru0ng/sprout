"""checks the forecast page: what it starts from, the accounts it counts and the plans you save."""
from fake_plaid import TODAY, account, tx
from datetime import date
from test_app import App, app
from typing import Any

STUDENT = "LOAN_PAYMENTS_STUDENT_LOAN_PAYMENT"
RATES = {"growth": 7000, "cash_growth": 3000, "home_growth": 3000, "inflation": 3000, "loan_rate": 6000, "tax": 15000}


def plan(**changes: Any) -> dict[str, Any]:
    """a complete plan to send."""
    return {"id": None, "name": "Plan", "born": None, "end_age": 90, "paycheck": 0, "income": None, "costs": None, "keep": None, "events": [], **RATES, **changes}


def event(kind: str, start: int, **changes: Any) -> dict[str, Any]:
    """a complete event to send."""
    return {"kind": kind, "name": kind.title(), "start": start, "until": None, "amount": 0, "share": 0, "down": 0, "rate": 0, "years": 0, **changes}


def months_back(count: int) -> int:
    """how many days ago the 10th of an earlier month was."""
    month = TODAY.year * 12 + TODAY.month - 1 - count
    return (TODAY - date(month // 12, month % 12 + 1, 10)).days


def history(app: App) -> None:
    """a paycheck, groceries and a loan payment in each of the last four months, with a bit of an older one."""
    rows = [tx("oldest", "chk", 1, months_back(5), "Cafe", "FOOD_AND_DRINK_COFFEE")]
    for back in range(1, 5):
        ago = months_back(back)
        rows += [tx(f"pay{back}", "chk", -3000, ago, "Employer", "INCOME_WAGES"), tx(f"food{back}", "chk", 1000, ago, "Grocer", "FOOD_AND_DRINK_GROCERIES"),
                 tx(f"interest{back}", "chk", -7, ago, "Interest", "INCOME_INTEREST_EARNED")]
    # this one started two months ago, so it isn't spread over all four
    rows += [tx(f"loan{back}", "chk", 200, months_back(back), "MOHELA", STUDENT) for back in (1, 2)]
    app.plaid.add("checkingbank", added=rows)
    app.connect("checkingbank", ["1111", "2222"])
    app.connect("visabank", ["3333"])


def add_loan(app: App) -> str:
    """a loan entered by hand that those payments go to. returns its id."""
    app.post("/api/loan", {"id": "", "name": "MOHELA", "as_of": TODAY.isoformat(), "pays": {"account": "chk", "payee": "mohela"},
                           "parts": [{"name": "", "balance": 500000, "rate": 4000, "due": None}]})
    [loan] = app.get("/api/loans")["loans"]
    return loan["id"]


def test_starts_from_every_account_and_can_leave_some_out(app: App) -> None:
    """it begins at your net worth, and turning an account off changes only the forecast."""
    assert app.get("/api/forecast")["accounts"] == []
    history(app)
    data, worth = app.get("/api/forecast"), app.get("/api/worth")
    assert data["total"] == app.get("/api/home")["net_worth"]
    assert all(one["on"] for one in data["accounts"])
    first = data["accounts"][0]
    app.post("/api/forecast/accounts", {"off": [first["id"]]})
    app.stop()
    app.start()
    after = app.get("/api/forecast")
    assert after["total"] == data["total"] - first["balance"]
    assert [one["id"] for one in after["accounts"] if not one["on"]] == [first["id"]]
    assert app.get("/api/worth") == worth
    # one connected later counts by itself
    app.plaid.accounts["investbank"] = [account("roth", "Roth IRA", "1741", "investment", "roth", 3000)]
    app.connect("investbank", ["1741"])
    assert app.get("/api/forecast")["total"] == after["total"] + 300000
    for off in (["nope"], [first["id"], "nope"], [5], None):
        app.post("/api/forecast/accounts", {"off": off}, expect=400)
    assert app.get("/api/forecast")["total"] == after["total"] + 300000
    app.post("/api/forecast/accounts", {"off": []})
    assert all(one["on"] for one in app.get("/api/forecast")["accounts"])


def test_a_usual_year_comes_from_full_months(app: App) -> None:
    """this month is left out, interest isn't income twice, and loan payments are kept apart."""
    history(app)
    usual = app.get("/api/forecast")["usual"]
    assert (usual["months"], usual["income"], usual["loans"]) == (4, 3600000, 0)
    # without a loan to go to, the payments are ordinary spending
    assert usual["costs"] == 1200000 + 40000 * 3
    loan = add_loan(app)
    usual = app.get("/api/forecast")["usual"]
    assert (usual["costs"], usual["loans"]) == (1200000, 240000)
    [found] = app.get("/api/forecast")["plans"]
    assert found["years"][-1]["owed"] == 0
    # with the loan left out, the money still leaves
    app.post("/api/forecast/accounts", {"off": [loan]})
    usual = app.get("/api/forecast")["usual"]
    assert (usual["costs"], usual["loans"]) == (1200000 + 240000, 0)


def test_a_loan_at_a_bank_is_paid_down(app: App) -> None:
    """its payments come from checking, and one nobody pays is named."""
    app.plaid.accounts["autobank"] = [account("car", "Auto Loan", "4444", "loan", "auto", 3000)]
    ago = [months_back(back) for back in range(1, 4)]
    app.plaid.add("autobank", added=[tx(f"in{day}", "car", -300, day, "Payment", "LOAN_PAYMENTS_CAR_PAYMENT") for day in ago])
    app.connect("autobank", ["4444"])
    assert app.get("/api/forecast")["stuck"] == ["Auto Loan"]
    app.plaid.add("checkingbank", added=[tx("old", "chk", 1, months_back(4), "Cafe", "FOOD_AND_DRINK_COFFEE")]
                  + [tx(f"out{day}", "chk", 300, day, "Auto Lender", "LOAN_PAYMENTS_CAR_PAYMENT") for day in ago])
    app.connect("checkingbank", ["1111", "2222"])
    data = app.get("/api/forecast")
    assert (data["stuck"], data["usual"]["loans"], data["usual"]["costs"]) == ([], 360000, 0)
    owed = [year["owed"] for year in data["plans"][0]["years"]]
    assert owed[2] == 0 and owed[0] <= 300000


def test_plans_are_kept_changed_and_removed(app: App) -> None:
    """a plan survives a restart with its events, and your own figures win."""
    history(app)
    year = TODAY.year
    events = [event("work", year + 5, share=100), event("yearly", year + 2, amount=-600000, until=year + 4), event("once", year + 3, amount=5000),
              event("home", year + 1, amount=30000000, down=3000000, rate=6000, years=30)]
    saved = app.post("/api/forecast", plan(born=year - 40, end_age=80, income=9000000, costs=1000, keep=100, events=events))["id"]
    app.stop()
    app.start()
    data = app.get("/api/forecast")
    [found] = data["plans"]
    assert (data["born"], found["id"], found["income"], found["keep"], found["years"][-1]["year"]) == (year - 40, saved, 9000000, 100, year + 40)
    assert [one["kind"] for one in found["events"]] == ["home", "yearly", "once", "work"]
    assert found["years"][1]["came"] == 9000000
    assert found["years"][1]["home"] == 30000000
    # work has stopped, and no other money comes in
    assert found["years"][5]["came"] == 0
    assert found["low"][-1] < found["years"][-1]["total"] < found["high"][-1]
    app.post("/api/forecast", plan(id=saved, name="Other", events=events[:1]))
    data = app.get("/api/forecast")
    assert (data["born"], data["plans"][0]["name"], len(data["plans"][0]["events"]), len(data["plans"][0]["years"])) == (None, "Other", 1, 31)
    app.post("/api/forecast/remove", {"id": saved})
    assert app.sql("SELECT COUNT(*) FROM forecast_events") == [(0,)]
    # the usual settings are back
    assert app.get("/api/forecast")["plans"][0]["id"] is None
    app.post("/api/forecast", plan(id=saved), expect=404)


def test_running_out_is_named(app: App) -> None:
    """a plan that spends more than it has says when."""
    history(app)
    app.post("/api/forecast", plan(income=0, costs=10000000))
    [found] = app.get("/api/forecast")["plans"]
    assert found["runs_out"] in (TODAY.year, TODAY.year + 1)
    app.post("/api/forecast", plan(name="Fine", income=100, costs=0))
    assert app.get("/api/forecast")["plans"][1]["runs_out"] is None


def test_bad_plans_are_refused(app: App) -> None:
    """nothing out of range is stored, and there is a limit to how many."""
    year = TODAY.year
    for changes in [{"name": " "}, {"growth": 15001}, {"growth": -1}, {"growth": None}, {"inflation": 10001}, {"tax": 50001}, {"end_age": 121}, {"born": year + 1}, {"born": 85},
                    {"income": -1}, {"costs": 1.5}, {"keep": "5"}, {"paycheck": 10**11}, {"events": [event("once", year, amount=1)] * 21},
                    *({"events": [bad]} for bad in [event("nope", year), event("once", year), event("once", year + 81, amount=1), event("work", year, share=101), event("work", year),
                                                    event("yearly", year, amount=1, until=year - 1), event("home", year, amount=100, down=101, years=30), event("home", year, amount=100, years=41)])]:
        app.post("/api/forecast", plan(**changes), expect=400)
    assert app.sql("SELECT COUNT(*) FROM forecasts") == [(0,)]
    for _ in range(4):
        app.post("/api/forecast", plan())
    app.post("/api/forecast", plan(), expect=409)
