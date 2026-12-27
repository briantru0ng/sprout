"""checks loans entered by hand: their balance, their payments and what they do to the totals."""
from test_app import App, app, both, recent
from datetime import timedelta
from fake_plaid import TODAY, tx
from typing import Any

STUDENT = "LOAN_PAYMENTS_STUDENT_LOAN_PAYMENT"
PAYS = {"account": "chk", "payee": "mohela"}


def owed(balance: Any, rate: Any = None, name: str = "", due: Any = None) -> dict[str, Any]:
    """one loan on a bill."""
    return {"name": name, "balance": balance, "rate": rate, "due": due}


def loan(**changes: Any) -> dict[str, Any]:
    """a complete loan to send, owed 30 days ago without interest."""
    day = (TODAY - timedelta(days=30)).isoformat()
    return {"id": "", "name": "MOHELA", "parts": [owed(2000000)], "as_of": day, "pays": PAYS, **changes}


def paid(app: App) -> None:
    """connects both banks, with one payment before the balance was entered and two after."""
    app.plaid.add("checkingbank", added=[
        tx("old", "chk", 200, 40, "MOHELA", STUDENT), tx("one", "chk", 200, 20, "MOHELA", STUDENT),
        # the bank calls this one a transfer
        tx("two", "chk", 150, 10, "MOHELA", "TRANSFER_OUT_ACCOUNT_TRANSFER"),
        tx("wait", "chk", 90, 0, "MOHELA", STUDENT, pending=True), tx("food", "chk", 30, 3, "Cafe", "FOOD_AND_DRINK_COFFEE")])
    both(app)


def only(app: App) -> Any:
    """the one loan there is."""
    [found] = app.get("/api/loans")["loans"]
    return found


def test_payments_lower_the_loan_and_count_once(app: App) -> None:
    """settled payments since that day come off, and each is spending, whatever the bank called it."""
    paid(app)
    before = app.get("/api/home")["net_worth"]
    app.post("/api/loan", loan())
    found = only(app)
    assert (found["balance"], found["paid"], found["interest"]) == (1965000, 35000, 0)
    assert (found["pays"]["account_name"], found["pays"]["name"]) == ("Checking", "MOHELA")
    home, worth = app.get("/api/home"), app.get("/api/worth?view=owed")
    assert home["net_worth"] == app.get("/api/worth")["total"] == before - 1965000
    assert [a["balance"] for a in worth["accounts"]] == [1965000, 60055]
    assert {row[0]: row[1:] for row in recent(app)}["two"] == ("spend", "bills.loans")
    assert not [item for item in home["review"] if item.get("merchant") == "MOHELA"]
    # the past is filled in from the day it was entered
    owed = app.sql("SELECT balance FROM balances WHERE account_id LIKE 'loan-%' ORDER BY day")
    assert (len(owed), owed[0], owed[9], owed[10], owed[20]) == (31, (2000000,), (2000000,), (1980000,), (1965000,))
    # it isn't a bank, so it uses no connection and can't be synced or disconnected
    accounts = app.get("/api/accounts")
    assert (len(accounts["banks"]), len(accounts["accounts"])) == (2, 3)
    assert app.post("/api/sync", {}) == {"updated": 2, "failed": 0}
    app.post("/api/disconnect", {"bank": "manual"}, 404)


def test_new_payments_and_changes(app: App) -> None:
    """a sync brings the balance down, a bounced payment is owed again, and a new balance starts over."""
    paid(app)
    app.post("/api/loan", loan())
    app.plaid.add("checkingbank", added=[tx("three", "chk", 100, 1, "MOHELA", STUDENT)])
    app.post("/api/sync", {})
    assert only(app)["balance"] == 1955000
    app.plaid.add("checkingbank", added=[tx("back", "chk", -100, 0, "MOHELA", STUDENT)])
    app.post("/api/sync", {})
    found = only(app)
    assert found["balance"] == 1965000
    app.post("/api/loan", loan(id=found["id"], name="Student loans", parts=[owed(1900000, 5500)], as_of=TODAY.isoformat()))
    found = only(app)
    assert (found["name"], found["balance"], found["paid"], found["parts"][0]["rate"]) == ("Student loans", 1900000, 0, 5500)
    app.post("/api/loan/remove", {"id": "chk"})
    app.post("/api/loan/remove", {"id": found["id"]})
    assert app.get("/api/loans")["loans"] == [] and len(app.get("/api/accounts")["accounts"]) == 3
    assert app.sql("SELECT 1 FROM balances WHERE account_id LIKE 'loan-%'") == []
    assert {row[0]: row[1:] for row in recent(app)}["two"] == ("move", "move")


def test_a_payment_is_never_a_transfer(app: App) -> None:
    """an equal deposit elsewhere was matched with the payment, until the loan says what it is."""
    app.plaid.add("checkingbank", added=[
        tx("out", "chk", 150, 5, "MOHELA", "TRANSFER_OUT_ACCOUNT_TRANSFER"),
        tx("in", "sav", -150, 5, "Deposit", "TRANSFER_IN_ACCOUNT_TRANSFER")])
    both(app)
    assert app.sql("SELECT status FROM transfers") == [("matched",)]
    app.post("/api/loan", loan())
    app.post("/api/sync", {})
    assert app.sql("SELECT status FROM transfers") == []
    assert {row[0]: row[1] for row in recent(app)}["out"] == "spend"
    # your own choice for one payment still wins
    app.post("/api/category", {"ids": ["out"], "category": "other.gifts", "always": False}, 400)
    app.post("/api/category", {"ids": ["out"], "category": "home.rent", "always": False})
    assert {row[0]: row[2] for row in recent(app)}["out"] == "home.rent"


def test_payees_and_refusals(app: App) -> None:
    """likely payees come first, and a loan that makes no sense is turned down."""
    paid(app)
    offered = app.get("/api/loan/payees")
    assert [(one["account"], one["payee"]) for one in offered["payees"]] == [("chk", "mohela"), ("chk", "cafe")]
    for wrong in [{"parts": []}, {"parts": [owed(1)] * 21}, {"parts": [owed(-1)]}, {"parts": [owed(None)]}, {"parts": [owed(600000000)] * 2},
                  {"parts": [owed(1, 100001)]}, {"parts": [owed(1, due=-1)]}, {"parts": [owed(1, due=1), owed(1)]}, {"parts": [owed(1, name="x" * 41)]}, {"name": " "}, {"as_of": "soon"},
                  {"as_of": (TODAY + timedelta(days=2)).isoformat()}, {"as_of": (TODAY - timedelta(days=800)).isoformat()},
                  {"pays": {"account": "chk", "payee": "nobody"}}, {"pays": {"account": "visa", "payee": "mohela"}}, {"pays": {}}]:
        app.post("/api/loan", loan(**wrong), 400)
    app.post("/api/loan", loan(id="loan-gone"), 404)
    app.post("/api/loan", loan())
    app.post("/api/loan", loan(name="Second"), 409)
    # one without payments is fine, and so is a second such
    app.post("/api/loan", loan(name="Second", pays=None))
    app.post("/api/loan", loan(name="Third", pays=None))
    assert [one["balance"] for one in app.get("/api/loans")["loans"]] == [1965000, 2000000, 2000000]


def test_one_bill_for_four_loans(app: App) -> None:
    """each payment is split between them, and they stay one debt in the totals."""
    paid(app)
    app.post("/api/loan", loan(parts=[owed(800000, name="2019"), owed(600000), owed(400000), owed(200000)]))
    found = only(app)
    # 350 paid in all, split 40, 30, 20 and 10 percent
    assert [(one["name"], one["balance"]) for one in found["parts"]] == [("2019", 786000), ("", 589500), ("", 393000), ("", 196500)]
    assert (found["entered"], found["balance"]) == (2000000, 1965000)
    # newest first
    splits = [(one["amount"], one["counted"], [share["share"] for share in one["shares"]]) for one in found["splits"]]
    assert splits == [(15000, True, [6000, 4500, 3000, 1500]), (20000, True, [8000, 6000, 4000, 2000])]
    # with balances from after the last payment there is still an example, and nothing comes off
    app.post("/api/loan", loan(id=found["id"], parts=[owed(300000), owed(100000)], as_of=TODAY.isoformat()))
    later = only(app)
    [split] = later["splits"]
    assert (later["balance"], split["amount"], split["counted"]) == (400000, 15000, False)
    assert [share["share"] for share in split["shares"]] == [11250, 3750]
    assert len(app.get("/api/worth?view=owed")["accounts"]) == 2
    app.post("/api/loan", loan(id=found["id"], parts=[owed(800000, 5000), owed(600000)]))
    assert [one["entered"] for one in only(app)["parts"]] == [800000, 600000]


def test_your_own_split(app: App) -> None:
    """the shares you type replace the estimate for every payment, and can be taken back."""
    paid(app)
    app.post("/api/loan", loan(parts=[owed(1000000, due=12000), owed(1000000, due=3000)]))
    found = only(app)
    assert [[share["share"] for share in split["shares"]] for split in found["splits"]] == [[12000, 3000], [16000, 4000]]
    assert [(one["balance"], one["due"]) for one in found["parts"]] == [(972000, 12000), (993000, 3000)]
    app.post("/api/loan", loan(id=found["id"], parts=[owed(1000000), owed(1000000)]))
    assert [one["balance"] for one in only(app)["parts"]] == [982500, 982500]


def test_older_loans_keep_their_balance(app: App) -> None:
    """a loan saved when it was one balance and one rate becomes a bill with one loan."""
    paid(app)
    app.post("/api/loan", loan(parts=[owed(2000000, 5500)]))
    before = only(app)
    app.stop()
    app.sql("ALTER TABLE loans ADD COLUMN balance INTEGER NOT NULL DEFAULT 2000000; ALTER TABLE loans ADD COLUMN rate INTEGER NOT NULL DEFAULT 5500; DROP TABLE loan_parts")
    app.start()
    assert only(app) == before
    app.stop()
    # bills from before the split could be typed in lack that column
    app.sql("ALTER TABLE loan_parts DROP COLUMN due")
    app.start()
    assert only(app) == before
    app.post("/api/loan", loan(name="Second", pays=None))
