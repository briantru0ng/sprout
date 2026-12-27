"""checks an account's type, and the money set aside in savings each month."""
from test_app import App, app
from fake_plaid import account, tx
from typing import Any

IN, OUT = "TRANSFER_IN_ACCOUNT_TRANSFER", "TRANSFER_OUT_ACCOUNT_TRANSFER"


def aside(app: App) -> dict[str, int]:
    """what each savings account got this month."""
    return {account["name"]: account["total"] for account in app.get("/api/home")["set_aside"]}


def second_bank(app: App) -> None:
    """a bank with two accounts for saving, one of them called checking."""
    app.plaid.accounts["savingsbank"] = [
        account("one", "Pot A", "5551", "depository", "savings", 100),
        account("two", "Pot B", "5552", "depository", "checking", 100)]


def types(app: App) -> dict[str, Any]:
    """each account's bank type and your own."""
    return {a["id"]: (a["subtype"], a["own_subtype"]) for a in app.get("/api/accounts")["accounts"]}


def test_choosing_a_type_sticks(app: App) -> None:
    """an account called checking counts as savings once you say so, also after a sync."""
    second_bank(app)
    app.plaid.add("checkingbank", added=[tx("o1", "chk", 300, 0, "To A", OUT), tx("o2", "chk", 200, 0, "To B", OUT)])
    app.plaid.add("savingsbank", added=[tx("i1", "one", -300, 0, "From", IN), tx("i2", "two", -200, 0, "From", IN)])
    app.connect("checkingbank", ["1111", "2222"])
    app.connect("savingsbank", ["5551", "5552"])
    assert aside(app) == {"Pot A": 30000}
    app.post("/api/account/type", {"account": "two", "type": "savings"})
    app.post("/api/sync", {})
    assert aside(app) == {"Pot A": 30000, "Pot B": 20000}
    assert types(app)["two"] == ("checking", "savings")
    assert {a["id"] for a in app.get("/api/goals")["accounts"] if a["saves"]} == {"sav", "one", "two"}
    # setting money aside is neither spending nor income
    home = app.get("/api/home")
    assert (home["spent"], home["income"]) == (0, 0)
    app.post("/api/account/type", {"account": "two", "type": None})
    assert aside(app) == {"Pot A": 30000}
    app.post("/api/account/type", {"account": "one", "type": "checking"})
    assert aside(app) == {}


def test_only_money_from_outside_savings_counts(app: App) -> None:
    """moves between savings accounts and money still in checking set nothing aside. interest stays, so it does."""
    second_bank(app)
    app.plaid.add("checkingbank", added=[
        # the other side isn't here yet
        tx("gone", "chk", 75, 0, "Transfer", OUT),
        tx("back", "sav", 40, 0, "Transfer", OUT), tx("home", "chk", -40, 0, "Transfer", IN),
        tx("across", "sav", 60, 0, "Transfer", OUT)])
    app.plaid.add("savingsbank", added=[
        tx("arrived", "one", -60, 0, "Transfer", IN),
        # sent from a bank that isn't connected
        tx("far", "one", -25, 0, "Transfer", IN),
        tx("interest", "one", -1, 0, "Interest", "INCOME_INTEREST_EARNED")])
    app.connect("checkingbank", ["1111", "2222"])
    app.connect("savingsbank", ["5551", "5552"])
    assert aside(app) == {"Pot A": 2600, "Savings": -4000}


def test_pay_sent_to_savings_is_income_and_set_aside(app: App) -> None:
    """part of a paycheck that lands in savings counts as both, once it is filed as income."""
    app.plaid.add("checkingbank", added=[
        tx("pay", "sav", -1000, 0, "Employer", "TRANSFER_IN_DEPOSIT"), tx("rest", "chk", -500, 0, "Employer 2", "INCOME_SALARY")])
    app.connect("checkingbank", ["1111", "2222"])
    app.post("/api/category", {"ids": ["pay"], "category": "move.savings"})
    assert (app.get("/api/home")["income"], aside(app)) == (50000, {"Savings": 100000})
    app.post("/api/category", {"ids": ["pay"], "category": "income"})
    assert (app.get("/api/home")["income"], aside(app)) == (150000, {"Savings": 100000})
    assert {line["id"]: line["saves"] for line in app.get("/api/activity")["lines"]} == {"pay": True, "rest": False}


def test_savings_elsewhere_count_when_filed(app: App) -> None:
    """a transfer filed as savings counts without its other side, and never twice with it."""
    app.plaid.add("checkingbank", added=[
        tx("far", "chk", 80, 0, "Far Bank", OUT), tx("near", "chk", 50, 0, "Near", OUT), tx("invest", "chk", 70, 0, "Broker", OUT),
        # the other half is still pending, so the two aren't matched yet
        tx("half", "sav", -50, 0, "From", IN, pending=True)])
    app.connect("checkingbank", ["1111", "2222"])
    app.post("/api/category", {"ids": ["far", "near"], "category": "move.savings"})
    app.post("/api/category", {"ids": ["invest"], "category": "move.invest"})
    assert aside(app) == {"Other savings": 8000, "Savings": 5000}
    assert app.get("/api/home")["spent"] == 0
    app.plaid.add("checkingbank", added=[tx("half", "sav", -50, 0, "From", IN)])
    app.post("/api/sync", {})
    assert app.sql("SELECT out_id, in_id, status FROM transfers") == [("near", "half", "matched")]
    assert aside(app) == {"Other savings": 8000, "Savings": 5000}


def test_money_sent_to_people_is_a_group(app: App) -> None:
    """a payment app transfer becomes spending in its own group, with a limit like any other."""
    app.plaid.add("checkingbank", added=[tx("v", "chk", 30, 0, "Venmo", "TRANSFER_OUT_TRANSFER_OUT_FROM_APPS")])
    app.connect("checkingbank", ["1111", "2222"])
    assert app.get("/api/home")["spent"] == 0
    app.post("/api/category", {"ids": ["v"], "category": "transfers.people"})
    [group] = app.get("/api/home")["groups"]
    assert (group["name"], group["total"], group["subs"][0]["name"]) == ("Transfers", 3000, "Sent to people")
    assert len(app.get("/api/activity?group=transfers")["lines"]) == 1
    app.post("/api/limit", {"group": "transfers", "amount": 10000})


def test_only_cash_accounts_have_a_choice(app: App) -> None:
    """a card can't be savings, and other words are refused."""
    app.connect("visabank", ["3333"])
    app.post("/api/account/type", {"account": "visa", "type": "savings"}, expect=404)
    app.post("/api/account/type", {"account": "nope", "type": "savings"}, expect=404)
    app.post("/api/account/type", {"account": "visa", "type": "loan"}, expect=400)


def test_older_database_gets_the_column(app: App) -> None:
    """a database from before types could be chosen opens, and a type can be set."""
    app.connect("checkingbank", ["1111", "2222"])
    app.stop()
    app.sql("DROP VIEW savers; DROP VIEW ledger; ALTER TABLE accounts DROP COLUMN own_subtype")
    app.start()
    app.post("/api/account/type", {"account": "chk", "type": "savings"})
    assert types(app) == {"chk": ("checking", "savings"), "sav": ("savings", None)}


def test_unsorted_deposits_are_named(app: App) -> None:
    """money nobody has explained isn't income, but the cash flow page can say how much there is."""
    app.plaid.add("checkingbank", added=[
        tx("odd", "chk", -40, 0, "Mystery", "OTHER_OTHER"), tx("friend", "chk", -30, 0, "Venmo", "TRANSFER_IN_TRANSFER_IN_FROM_APPS"),
        tx("pay", "chk", -500, 0, "Job", "INCOME_SALARY"), tx("buy", "chk", 20, 0, "Shop", "FOOD_AND_DRINK_COFFEE")])
    app.connect("checkingbank", ["1111", "2222"])
    home = app.get("/api/home")
    assert (home["income"], home["unsorted_in"]) == (50000, 7000)
    app.post("/api/category", {"ids": ["odd"], "category": "income"})
    home = app.get("/api/home")
    assert (home["income"], home["unsorted_in"]) == (54000, 3000)
