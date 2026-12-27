"""checks limits, recurring bills and the long view."""
from fake_plaid import TODAY, tx
from test_app import App, app
from datetime import date
from typing import Any

GYM = "PERSONAL_CARE_GYMS_AND_FITNESS_CENTERS"
FOOD = "FOOD_AND_DRINK_GROCERIES"


def ago(day: date) -> int:
    """how many days back a date is."""
    return (TODAY - day).days


def monthly(name: str, amount: float, last: int) -> list[dict[str, Any]]:
    """three charges 30 days apart, the latest one this many days ago."""
    return [tx(f"{name}-{i}", "visa", amount, last + 30 * i, name, GYM) for i in range(3)]


def group(app: App, slug: str) -> Any:
    """one group on the budget page."""
    [found] = [g for g in app.get("/api/plan")["groups"] if g["slug"] == slug]
    return found


def test_limit_is_kept_changed_and_removed(app: App) -> None:
    """a limit survives a restart, and going past it is worth knowing."""
    app.plaid.add("visabank", added=[tx("t", "visa", 50, 0, "Grocer", FOOD)])
    app.connect("visabank", ["3333"])
    assert (group(app, "food")["spent"], group(app, "food")["limit"]) == (5000, None)
    app.post("/api/limit", {"group": "food", "amount": 9000})
    app.post("/api/limit", {"group": "food", "amount": 4000})
    app.stop()
    app.start()
    assert group(app, "food")["limit"] == 4000
    assert "Food: $10.00 over your $40.00 limit." in app.get("/api/home")["insights"]["facts"]
    app.post("/api/limit", {"group": "food", "amount": None})
    assert group(app, "food")["limit"] is None


def test_one_category_can_have_a_limit(app: App) -> None:
    """it counts only that category, sits under its group, and passing it is worth knowing."""
    app.plaid.add("visabank", added=[tx("t", "visa", 50, 0, "Grocer", FOOD), tx("c", "visa", 9, 0, "Cafe", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    app.post("/api/limit", {"group": "food.coffee", "amount": 500})
    slugs = [entry["slug"] for entry in app.get("/api/plan")["groups"]]
    assert slugs[slugs.index("food") + 1] == "food.coffee"
    coffee = group(app, "food.coffee")
    assert (coffee["name"], coffee["parent"], coffee["spent"], coffee["limit"]) == ("Coffee", "Food", 900, 500)
    assert (group(app, "food")["parent"], group(app, "food")["spent"], group(app, "food")["limit"]) == (None, 5900, None)
    assert "Coffee: $4.00 over your $5.00 limit." in app.get("/api/home")["insights"]["facts"]


def test_bad_limits_are_refused(app: App) -> None:
    """only real groups and sensible amounts are stored."""
    for body in [{"group": "nope", "amount": 1}, {"group": "food.nope", "amount": 1}, {"group": "income", "amount": 1}, {"group": "move.card", "amount": 1}, {"group": "uncategorized", "amount": 1}, {"amount": 1},
                 {"group": "food", "amount": 0}, {"group": "food", "amount": -5}, {"group": "food", "amount": 10**9},
                 {"group": "food", "amount": "12"}, {"group": "food", "amount": 1.5}]:
        app.post("/api/limit", body, expect=400)
    assert app.sql("SELECT * FROM limits") == []


def test_bills_are_found_and_missed(app: App) -> None:
    """a bill is expected, then late, then forgotten. one-offs never show."""
    app.plaid.add("visabank", added=[*monthly("Gym", 35, 10), *monthly("Pool", 20, 45), *monthly("Old", 15, 63),
                                     tx("once", "visa", 90, 3, "Shop", FOOD)])
    app.connect("visabank", ["3333"])
    states = {bill["merchant"]: bill["state"] for bill in app.get("/api/plan")["bills"]}
    assert states == {"Gym": "expected", "Pool": "late"}
    # a bank that isn't syncing can't prove a charge is missing
    app.plaid.errors["visabank"] = "ITEM_LOGIN_REQUIRED"
    app.post("/api/sync", {})
    states = {bill["merchant"]: bill["state"] for bill in app.get("/api/plan")["bills"]}
    assert states == {"Gym": "expected", "Pool": "unknown"}
    app.plaid.errors.clear()
    app.post("/api/disconnect", {"bank": "visabank"})
    assert app.get("/api/plan")["bills"] == []


def test_a_bill_is_not_stretched_over_the_month(app: App) -> None:
    """the forecast counts a paid bill once, however early in the month it is."""
    app.plaid.add("visabank", added=monthly("Gym", 35, 0))
    app.connect("visabank", ["3333"])
    assert (group(app, "health")["spent"], group(app, "health")["heading"]) == (3500, 3500)


def test_months_and_years(app: App) -> None:
    """transfers stay out, and last year is cut at the same date as this one."""
    start = date(TODAY.year - 1, 1, 1)
    app.plaid.add("checkingbank", added=[
        tx("old", "chk", 100, ago(start), "Grocer", FOOD),
        tx("later", "chk", 70, ago(TODAY) + 364, "Grocer", FOOD),
        tx("now", "chk", 30, 0, "Grocer", FOOD), tx("odd", "chk", 7, 0, "Mystery", "OTHER_OTHER"), tx("pay", "chk", -200, 0, "Employer", "INCOME_SALARY"),
        tx("out", "chk", 500, 0, "To savings", "TRANSFER_OUT_ACCOUNT_TRANSFER"),
        tx("in", "sav", -500, 0, "From checking", "TRANSFER_IN_ACCOUNT_TRANSFER")])
    app.connect("checkingbank", ["1111", "2222"])
    trends = app.get("/api/trends")
    assert len(trends["months"]) == 12
    latest = trends["months"][-1]
    assert (latest["month"], latest["income"], latest["spent"]) == (f"{TODAY:%Y-%m}", 20000, 3700)
    assert latest["groups"] == [{"slug": "food", "name": "Food", "total": 3000}, {"slug": "uncategorized", "name": "Uncategorized", "total": 700}]
    assert all(sum(part["total"] for part in month["groups"]) == month["spent"] for month in trends["months"])
    years = trends["years"]
    assert years["year"] == TODAY.year
    # 364 days ago is one or two days past the same date last year, unless that is already this year
    late = date.fromordinal(TODAY.toordinal() - 364)
    this_year = 3700 + (7000 if late.year == TODAY.year else 0)
    assert (years["before"], years["now"]) == (10000, this_year)


def test_short_history_makes_no_claims(app: App) -> None:
    """months before the first purchase and an unseen last year are left out, not shown as zero."""
    assert app.get("/api/trends") == {"months": app.get("/api/trends")["months"], "years": None}
    app.plaid.add("visabank", added=[tx("t", "visa", 5, 40, "Grocer", FOOD)])
    app.connect("visabank", ["3333"])
    trends = app.get("/api/trends")
    assert (len(trends["months"]) in (2, 3), trends["years"]) == (True, None)
