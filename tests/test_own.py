"""checks the categories and savings goals people add themselves."""
from fake_plaid import TODAY, account, tx
from test_app import App, app, both
from datetime import timedelta
from typing import Any


def named(app: App) -> dict[str, dict[str, Any]]:
    """every category on offer, by name."""
    return {sub["name"]: sub for group in app.get("/api/categories") for sub in group["subs"]}


def past(app: App, days_ago: int, **balances: int) -> None:
    """records older balances, in cents."""
    values = ", ".join(f"('{key}', (SELECT MAX(day) FROM balances) - {days_ago}, {cents})" for key, cents in balances.items())
    app.sql(f"INSERT INTO balances VALUES {values}")


def part(account: str, amount: int | None = None) -> dict[str, Any]:
    """a set amount from an account, or all that's left in it."""
    return {"account": account, "amount": amount}


def goal(**changes: Any) -> dict[str, Any]:
    """a complete goal to send."""
    return {"id": None, "name": "House", "target": 2000000, "by": None, "parts": [part("sav")], **changes}


def test_added_category_counts_like_any_other(app: App) -> None:
    """it shows its name everywhere and adds to its group, and removing it undoes the filing."""
    app.plaid.add("visabank", added=[tx("a", "visa", 6, 0, "Boba Bar", "FOOD_AND_DRINK_RESTAURANT"), tx("b", "visa", 7, 1, "Boba Bar", "FOOD_AND_DRINK_RESTAURANT")])
    both(app)
    slug = app.post("/api/category/save", {"name": " Boba ", "group": "food"})["slug"]
    app.post("/api/category", {"ids": ["a"], "category": slug, "always": True})
    assert {line["label"] for line in app.get("/api/activity?q=boba")["lines"]} == {"Boba"}
    assert app.get("/api/activity?group=food")["spent"] == 1300
    assert app.get(f"/api/activity?group={slug}")["spent"] == 1300
    assert "food.boba" in app.raw("GET", "/api/export.csv", app.owner())[1]
    own = named(app)["Boba"]
    app.post("/api/category/save", {"id": own["own"], "name": "Bubble tea"})
    assert app.get("/api/activity?q=boba")["lines"][0]["label"] == "Bubble tea"
    app.post("/api/category/remove", {"id": own["own"]})
    assert {line["label"] for line in app.get("/api/activity?q=boba")["lines"]} == {"Eating out"}
    app.post("/api/category", {"ids": ["a"], "category": slug}, expect=400)
    # the number isn't used again, so an old page can't file into a different category
    assert app.post("/api/category/save", {"name": "Snacks", "group": "food"})["slug"] != slug


def test_bad_categories_are_refused(app: App) -> None:
    """names must be new in their group, sensible, and in a real group."""
    app.post("/api/category/save", {"name": "Pets", "group": "other"})
    for body, status in [({"name": "pets", "group": "other"}, 409), ({"name": "coffee", "group": "food"}, 409), ({"name": "  ", "group": "food"}, 400),
                         ({"name": "x" * 41, "group": "food"}, 400), ({"name": "Tea", "group": "nope"}, 400), ({"name": "card payment", "group": "move"}, 409), ({"name": "Income", "group": "income"}, 409), ({"name": "Tea", "id": 99}, 404)]:
        app.post("/api/category/save", body, expect=status)
    app.post("/api/category/save", {"name": "Pets", "group": "home"})
    app.post("/api/category/remove", {"id": 99}, expect=404)


def test_added_group_counts_like_a_built_in_one(app: App) -> None:
    """spending and limits reach it and its categories, and removing it undoes all of that."""
    app.plaid.add("visabank", added=[tx("a", "visa", 30, 0, "Vet", "MEDICAL_VETERINARY_SERVICES"), tx("b", "visa", 12, 0, "Pet Shop", "GENERAL_MERCHANDISE_PET_SUPPLIES")])
    both(app)
    pets = app.post("/api/group/save", {"name": "Pets"})["slug"]
    toys = app.post("/api/category/save", {"name": "Toys", "group": pets})["slug"]
    app.post("/api/category", {"ids": ["a"], "category": pets, "always": True})
    app.post("/api/category", {"ids": ["b"], "category": toys})
    [found] = [g for g in app.get("/api/home")["groups"] if g["slug"] == pets]
    assert (found["name"], found["total"], [sub["name"] for sub in found["subs"]]) == ("Pets", 4200, ["Pets", "Toys"])
    assert app.get(f"/api/activity?group={pets}")["spent"] == 4200
    assert app.get(f"/api/activity?group={pets}&category={pets}")["spent"] == 3000
    app.post("/api/limit", {"group": pets, "amount": 4000})
    app.post("/api/limit", {"group": toys, "amount": 9000})
    assert "Pets: $2.00 over your $40.00 limit." in app.get("/api/home")["insights"]["facts"]
    csv = app.raw("GET", "/api/export.csv", app.owner())[1]
    assert '"pets",spend' in csv and '"pets.toys",spend' in csv
    [group] = [g for g in app.get("/api/categories") if g["slug"] == pets]
    app.post("/api/group/save", {"id": group["own"], "name": "Animals"})
    assert {g["name"] for g in app.get("/api/plan")["groups"]} >= {"Animals", "Toys"}
    app.post("/api/look", {"slug": toys, "icon": "gift"})
    app.post("/api/group/remove", {"id": group["own"]})
    assert app.sql("SELECT id, category FROM ledger ORDER BY id") == [("a", "health.doctor"), ("b", "shopping.general")]
    for table in ["limits", "looks", "rules", "own_categories", "own_groups"]:
        assert app.sql(f"SELECT * FROM {table}") == [], table
    assert app.post("/api/group/save", {"name": "Pets"})["slug"] != pets


def test_added_group_for_money_in(app: App) -> None:
    """what is filed there is income, shown apart from the rest, and never spending."""
    app.plaid.add("checkingbank", added=[tx("a", "chk", -300, 0, "Client", "TRANSFER_IN_DEPOSIT"), tx("p", "chk", -200, 0, "Employer", "INCOME_SALARY")])
    both(app)
    side = app.post("/api/group/save", {"name": "Side work", "is_income": True})["slug"]
    app.post("/api/category", {"ids": ["a"], "category": side})
    home = app.get("/api/home")
    assert (home["income"], home["spent"], home["groups"]) == (50000, 0, [])
    assert [(part["name"], part["total"]) for part in home["earned"]] == [("Income", 20000), ("Side work", 30000)]
    assert app.get(f"/api/activity?group={side}")["income"] == 30000
    assert app.get("/api/activity?group=income")["income"] == 50000
    app.post("/api/limit", {"group": side, "amount": 100}, expect=400)


def test_bad_groups_and_looks_are_refused(app: App) -> None:
    """names are new, and a look needs a real category and a colour that is allowed."""
    pets = app.post("/api/group/save", {"name": "Pets"})["slug"]
    for body, status in [({"name": "pets"}, 409), ({"name": "shopping"}, 409), ({"name": "Money in"}, 409), ({"name": " "}, 400), ({"name": "X", "id": 99}, 404)]:
        app.post("/api/group/save", body, expect=status)
    app.post("/api/category/save", {"name": "pets", "group": pets}, expect=409)
    app.post("/api/group/remove", {"id": 99}, expect=404)
    app.post("/api/look", {"slug": pets, "icon": "\U0001f436", "color": "cyan"})
    app.post("/api/look", {"slug": "food", "icon": "cart"})
    for body in [{"slug": "nope", "icon": "cart"}, {"slug": "food", "color": "cyan"}, {"slug": pets, "color": "red"}, {"slug": pets, "icon": "x" * 21}]:
        app.post("/api/look", body, expect=400)
    looks = {g["slug"]: (g["icon"], g["color"]) for g in app.get("/api/categories")}
    assert (looks[pets], looks["food"], looks["home"]) == (("\U0001f436", "cyan"), ("cart", None), (None, None))
    app.post("/api/look", {"slug": "food", "icon": None})
    assert app.sql("SELECT slug FROM looks") == [(pets,)]


def test_goal_adds_up_its_accounts(app: App) -> None:
    """progress is what the accounts hold, and the pace is how fast they grew."""
    both(app)
    app.post("/api/goal", goal(parts=[part("sav"), part("chk")], by=(TODAY + timedelta(days=300)).isoformat()))
    [found] = app.get("/api/goals")["goals"]
    assert (found["saved"], found["pace"], found["arrives"]) == (500010, None, None)
    assert found["needed"] == 149999
    past(app, 60, sav=80000, chk=360010)
    [found] = app.get("/api/goals")["goals"]
    assert found["pace"] == 30000
    assert found["arrives"] == (TODAY + timedelta(days=1499)).isoformat()
    # one account with a shorter history must not look like a gain
    app.sql("DELETE FROM balances WHERE account_id = 'chk' AND day < (SELECT MAX(day) FROM balances)")
    assert app.get("/api/goals")["goals"][0]["pace"] is None


def test_an_account_counts_once(app: App) -> None:
    """two goals can't claim the same balance, and debts can't be saved in."""
    both(app)
    app.post("/api/goal", goal())
    app.post("/api/goal", goal(name="Trip"), expect=409)
    app.post("/api/goal", goal(name="Trip", parts=[part("chk")]))
    [house, trip] = app.get("/api/goals")["goals"]
    assert (house["saved"], trip["saved"]) == (100000, 400010)
    app.post("/api/goal", goal(id=house["id"], target=90000))
    assert app.get("/api/goals")["goals"][0]["target"] == 90000
    for bad in [{"parts": [part("visa")]}, {"parts": []}, {"parts": [part("nope")]}, {"parts": [part("sav")] * 2}, {"parts": [part("sav", 100001)]}, {"parts": [part("sav", -1)]}, {"target": 0}, {"target": 1.5}, {"name": ""}, {"by": "2020-01-01"}, {"by": "soon"}]:
        app.post("/api/goal", goal(id=house["id"]) | bad, expect=400)
    app.post("/api/goal", goal(id=99), expect=409)
    app.post("/api/goal/remove", {"id": house["id"]})
    app.post("/api/goal", goal(id=house["id"]), expect=404)
    assert [g["name"] for g in app.get("/api/goals")["goals"]] == ["Trip"]
    assert {a["id"]: a["rest"] for a in app.get("/api/goals")["accounts"]} == {"chk": trip["id"], "sav": None}


def test_one_account_splits_between_goals(app: App) -> None:
    """set amounts come out first, one goal gets the rest, and nothing counts twice."""
    both(app)
    app.post("/api/goal", goal(name="Trip", parts=[part("sav", 30000)]))
    app.post("/api/goal", goal(name="Fund"))
    app.post("/api/goal", goal(name="Car", parts=[part("sav", 20050)]))
    def saved() -> dict[str, int]:
        return {g["name"]: g["saved"] for g in app.get("/api/goals")["goals"]}
    assert saved() == {"Trip": 30000, "Fund": 49950, "Car": 20050}
    app.post("/api/goal", goal(name="Extra", parts=[part("sav", 49951)]), expect=400)
    trip = app.get("/api/goals")["goals"][0]
    assert (trip["grows"], trip["pace"]) == (False, None)
    # a goal's own amount is free to it when it changes
    app.post("/api/goal", goal(id=trip["id"], name="Trip", parts=[part("sav", 79950)]))
    assert saved() == {"Trip": 79950, "Fund": 0, "Car": 20050}
    # taking money out leaves the account short, which is said instead of hidden
    app.sql("UPDATE accounts SET balance = 90000 WHERE id = 'sav'")
    assert saved()["Fund"] == 0
    assert next(a["left"] for a in app.get("/api/goals")["accounts"] if a["id"] == "sav") == -10000


def test_older_goals_keep_their_accounts(app: App) -> None:
    """goals from when each took a whole account still open, with all that's left in it."""
    both(app)
    app.sql("""CREATE TABLE goal_accounts (account_id TEXT PRIMARY KEY, goal_id INTEGER NOT NULL);
        INSERT INTO goals VALUES (7, 'Old', 500000, NULL); INSERT INTO goal_accounts VALUES ('sav', 7)""")
    app.stop()
    app.start()
    [old] = app.get("/api/goals")["goals"]
    assert (old["name"], old["saved"], old["parts"][0]["amount"]) == ("Old", 100000, None)
    assert app.sql("SELECT name FROM sqlite_master WHERE name = 'goal_accounts'") == []


def test_disconnected_accounts_are_named_as_missing(app: App) -> None:
    """an old balance isn't counted, and the goal says so."""
    both(app)
    app.post("/api/goal", goal())
    app.post("/api/disconnect", {"bank": "checkingbank"})
    [found] = app.get("/api/goals")["goals"]
    assert (found["saved"], found["missing"]) == (0, 1)


def test_review_explains_itself(app: App) -> None:
    """an unmatched deposit says what the bank called it and where it landed, and can be income."""
    app.plaid.add("checkingbank", added=[tx("int", "sav", -34.04, 20, "Deposit SAV Int Paid", "TRANSFER_IN_DEPOSIT")])
    both(app)
    [item] = app.get("/api/home")["review"]
    assert (item["type"], item["bank_says"], item["account"], item["mask"], item["bank"]) == ("one_sided", "a deposit", "Savings", "2222", "checkingbank bank")
    app.post("/api/category", {"ids": ["int"], "category": "income"})
    assert app.get("/api/home")["review"] == []
    assert app.sql("SELECT kind FROM ledger WHERE id = 'int'") == [("income",)]


def test_several_filed_at_once(app: App) -> None:
    """a selection is filed together or not at all, and its merchants can be remembered."""
    app.plaid.add("checkingbank", added=[tx(key, "chk", 10, 3, name, "OTHER_OTHER") for key, name in [("a", "One"), ("b", "Two"), ("c", "Three")]])
    both(app)
    send = {"ids": ["a", "b"], "category": "food.out"}
    for wrong, status in [({"ids": []}, 400), ({"ids": ["a", 5]}, 400), ({"ids": ["a"] * 201}, 400), ({"ids": ["a", "gone"]}, 404), ({"category": "nope"}, 400)]:
        app.post("/api/category", {**send, **wrong}, status)
    assert len(app.get("/api/home")["review"]) == 3
    app.post("/api/category", send)
    assert [item["id"] for item in app.get("/api/home")["review"]] == ["c"]
    app.post("/api/category", {"ids": ["b", "c"], "category": "fun.out", "always": True})
    assert app.sql("SELECT id, category FROM ledger ORDER BY id") == [("a", "food.out"), ("b", "fun.out"), ("c", "fun.out")]
    assert app.sql("SELECT merchant_key FROM rules ORDER BY 1") == [("three",), ("two",)]
