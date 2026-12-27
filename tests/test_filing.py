"""checks that filing something leaves nothing behind: matches, older choices and labels."""
from test_app import App, app, both
from fake_plaid import account, tx
from typing import Any

OUT, IN = "TRANSFER_OUT_ACCOUNT_TRANSFER", "TRANSFER_IN_ACCOUNT_TRANSFER"
SHOP = "GENERAL_MERCHANDISE_ELECTRONICS"


def file(app: App, category: str, *ids: str, **more: Any) -> Any:
    """files transactions."""
    return app.post("/api/category", {"ids": list(ids), "category": category, **more})


def rows(app: App) -> dict[str, tuple[str, str]]:
    """how every transaction counts, and as what."""
    return {row[0]: row[1:] for row in app.sql("SELECT id, kind, category FROM ledger")}


def pairs(app: App) -> list[Any]:
    """every match with its state."""
    return app.sql("SELECT out_id, in_id, status FROM transfers ORDER BY 1, 2")


def moved(app: App) -> None:
    """a matched transfer from checking to savings."""
    app.plaid.add("checkingbank", added=[tx("o", "chk", 50, 9, "To", OUT), tx("i", "sav", -50, 9, "From", IN)])
    both(app)
    assert pairs(app) == [("o", "i", "matched")]


def test_changing_your_mind_restores_the_match(app: App) -> None:
    """filing half of a transfer as spending and back again pairs it up as before."""
    moved(app)
    file(app, "food.out", "o")
    app.post("/api/sync", {})
    assert app.get("/api/home")["spent"] == 5000
    file(app, "move", "o")
    assert pairs(app) == [("o", "i", "matched")]
    assert app.get("/api/home")["review"] == []
    # the same through a rule for the merchant
    file(app, "food.out", "o", always=True)
    app.post("/api/sync", {})
    assert app.get("/api/home")["spent"] == 5000
    file(app, "move", "o", always=True)
    assert pairs(app) == [("o", "i", "matched")]


def test_removing_a_category_restores_the_match(app: App) -> None:
    """what was filed under a removed category really goes back to how it was."""
    moved(app)
    slug = app.post("/api/category/save", {"name": "Pets", "group": "other"})["slug"]
    file(app, slug, "o", always=True)
    [own] = [sub["own"] for group in app.get("/api/categories") for sub in group["subs"] if sub["own"]]
    app.post("/api/category/remove", {"id": own})
    assert pairs(app) == [("o", "i", "matched")]


def test_no_to_a_suggestion_stays_no(app: App) -> None:
    """an answer about a pair isn't forgotten when one side is filed and filed again."""
    app.plaid.add("checkingbank", added=[tx("o", "chk", 50, 0, "Bill", SHOP)])
    app.plaid.add("visabank", added=[tx("i", "visa", -50, 0, "Payment", "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT")])
    both(app)
    app.post("/api/transfer", {"out_id": "o", "in_id": "i", "same": False})
    file(app, "food.out", "o")
    file(app, "move", "o")
    assert pairs(app) == [("o", "i", "rejected")]


def test_a_matched_one_never_looks_like_spending(app: App) -> None:
    """a rule for the merchant doesn't relabel its matched transfers, which still don't count."""
    app.plaid.add("checkingbank", added=[
        tx("o", "chk", 50, 9, "Bank", OUT), tx("i", "sav", -50, 9, "From", IN), tx("fee", "chk", 5, 1, "Bank", SHOP)])
    both(app)
    file(app, "bills.fees", "fee", always=True)
    assert rows(app) == {"o": ("move", "move"), "i": ("move", "move"), "fee": ("spend", "bills.fees")}


def test_an_income_rule_leaves_purchases_alone(app: App) -> None:
    """an employer you also pay, like a university, isn't negative income."""
    app.plaid.add("checkingbank", added=[tx("pay", "chk", -900, 1, "State U", IN), tx("book", "chk", 40, 1, "State U", SHOP)])
    both(app)
    file(app, "income", "pay", always=True)
    home = app.get("/api/home")
    assert (home["income"], home["spent"]) == (90000, 4000)
    # calling money out income is still possible, one at a time
    file(app, "income", "book", always=True)
    assert app.get("/api/home")["income"] == 86000


def test_always_says_what_it_left(app: App) -> None:
    """older ones filed one by one stay until you say otherwise."""
    app.plaid.add("checkingbank", added=[tx(key, "sav", -900, day, "Employer", IN) for key, day in [("a", 1), ("b", 2), ("c", 3)]])
    both(app)
    file(app, "move.savings", "a", "b")
    assert file(app, "income", "c", always=True)["left"] == 2
    assert rows(app)["a"] == ("move", "move.savings")
    assert file(app, "income", "c", always=True, all=True)["left"] == 0
    assert {row for row in rows(app).values()} == {("income", "income")}


def test_income_and_moves_can_be_listed(app: App) -> None:
    """the list can be narrowed to what isn't spending too."""
    moved(app)
    app.plaid.add("checkingbank", added=[tx("pay", "chk", -900, 9, "Job", "INCOME_SALARY"), tx("s", "chk", 7, 9, "Shop", SHOP)])
    app.post("/api/sync", {})
    seen = {group: app.get(f"/api/activity?q=o&group={group}") for group in ["income", "move", "shopping"]}
    assert {key: {line["id"] for line in data["lines"]} for key, data in seen.items()} == {"income": {"pay"}, "move": {"o"}, "shopping": {"s"}}
    assert seen["income"]["income"] == 90000


def test_older_refusals_by_filing_are_repaired(app: App) -> None:
    """a database from before keeps a filed half apart, and pairs it again once it is a move."""
    moved(app)
    file(app, "food.out", "o")
    app.sql("UPDATE transfers SET status = 'rejected'; DELETE FROM meta WHERE key = 'filed_pairs'")
    app.stop()
    app.start()
    assert pairs(app) == [("o", "i", "filed")]
    file(app, "move", "o")
    assert pairs(app) == [("o", "i", "matched")]


def add(app: App, name: str, group: str) -> str:
    """adds a category and returns its slug."""
    return app.post("/api/category/save", {"name": name, "group": group})["slug"]


def test_own_income_and_moves_count_like_the_built_in_ones(app: App) -> None:
    """a category added under income is income, and one added under moves is never spending."""
    app.plaid.add("checkingbank", added=[
        tx("pay", "sav", -900, 1, "State U", IN), tx("book", "chk", 40, 1, "State U", SHOP), tx("o", "chk", 50, 1, "Fund", SHOP)])
    both(app)
    salary, pot = add(app, "Salary", "income"), add(app, "Holiday pot", "move")
    file(app, salary, "pay", always=True)
    file(app, pot, "o")
    home = app.get("/api/home")
    # the rule leaves the purchase alone, and pay that lands in savings is set aside too
    assert (home["income"], home["spent"], home["set_aside"][0]["total"]) == (90000, 4000, 90000)
    lines = {line["id"]: line["label"] for line in app.get("/api/activity?q=u")["lines"]}
    assert (lines["pay"], lines["o"]) == ("Salary", "Holiday pot")
    assert [line["id"] for line in app.get("/api/activity?q=u&group=income")["lines"]] == ["pay"]
    # no limit for what isn't spending
    app.post("/api/limit", {"group": "income", "amount": 100}, expect=400)
    [own] = [sub["own"] for group in app.get("/api/categories") for sub in group["subs"] if sub["name"] == "Salary"]
    app.post("/api/category/remove", {"id": own})
    assert rows(app)["pay"] == ("move", "move")


def test_a_match_survives_your_own_kind_of_move(app: App) -> None:
    """naming a matched transfer doesn't split it."""
    moved(app)
    pot = add(app, "Holiday pot", "move")
    file(app, pot, "o")
    assert (pairs(app), rows(app)["o"]) == ([("o", "i", "matched")], ("move", pot))


def test_a_move_says_where_it_came_from_and_went(app: App) -> None:
    """a matched transfer is one line naming both accounts, and an unknown side stays unknown."""
    card = "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT"
    app.plaid.add("checkingbank", added=[
        tx("pays", "chk", 80, 1, "Row pay", card), tx("alone", "chk", 70, 1, "Row wire", SHOP), tx("shop", "chk", 9, 1, "Row shop", SHOP)])
    app.plaid.add("visabank", added=[tx("paid", "visa", -80, 1, "Row thanks", card)])
    both(app)
    file(app, "move", "alone")
    lines = {line["id"]: line for line in app.get("/api/activity?q=row")["lines"]}
    ends = {key: tuple(line[end] and line[end]["name"] for end in ("from", "to")) for key, line in lines.items()}
    assert ends == {"pays": ("Checking", "Visa"), "alone": ("Checking", None), "shop": (None, None)}
    assert lines["pays"]["from"]["bank"] != lines["pays"]["to"]["bank"]
    # what finds only one half still shows the transfer, with the same ends
    for query in ["q=thanks", "account=visa"]:
        [line] = app.get(f"/api/activity?{query}")["lines"]
        assert (line["id"], line["from"]["name"], line["to"]["name"]) == ("paid", "Checking", "Visa")


def test_one_line_keeps_the_name_you_gave_either_half(app: App) -> None:
    """the half you filed speaks for both, and calling it spending brings both back."""
    moved(app)
    shown = lambda: [(line["id"], line["category"]) for line in app.get("/api/activity?group=move")["lines"] if line["id"] in "oi"]
    assert shown() == [("o", "move")]
    file(app, "move.savings", "i")
    assert shown() == [("i", "move.savings")]
    file(app, "food.coffee", "i")
    assert {"o", "i"} <= {line["id"] for line in app.get("/api/activity")["lines"]}


def test_a_loan_payment_never_pairs_with_someone_elses_money(app: App) -> None:
    """a car payment the bank calls a transfer is spending, and the same amount by zelle gets its own question."""
    app.plaid.accounts["autobank"] = [account("car", "Auto Loan", "4444", "loan", "auto", 9000)]
    app.plaid.add("checkingbank", added=[
        tx("pays", "sav", 312.40, 8, "Transfer", OUT), tx("friend", "chk", -312.40, 9, "Zelle from Pat", IN)])
    both(app)
    # without the loan's side it looks like one transfer
    assert pairs(app) == [("pays", "friend", "matched")]
    app.plaid.add("autobank", added=[tx("paid", "car", -312.40, 8, "Payment received", "LOAN_PAYMENTS_CAR_PAYMENT")])
    app.connect("autobank", ["4444"])
    assert pairs(app) == []
    assert rows(app) == {"pays": ("spend", "bills.loans"), "friend": ("move", "move"), "paid": ("move", "transport.car")}
    home = app.get("/api/home")
    assert (home["spent"], [item["id"] for item in home["review"]]) == (31240, ["friend"])
    file(app, "income", "friend")
    assert app.get("/api/home")["income"] == 31240
    # your own word still wins
    file(app, "move", "pays")
    assert rows(app)["pays"] == ("move", "move")
