"""runs the real binary against a fake plaid and checks the numbers that come out."""
from fake_plaid import TODAY, FakePlaid, account, tx
from authenticator import code
from http.client import HTTPConnection
from urllib.parse import quote
from subprocess import PIPE, STDOUT, Popen, run
from collections.abc import Iterator
from json import dumps, loads
from time import sleep, time
from datetime import timedelta
from pathlib import Path
from socket import socket
from typing import Any
from hmac import digest
from pytest import fixture

BINARY = Path(__file__).parent.parent / "target/release/sprout"
HOST = "maple.example.ts.net"
LOGIN = "brian@example.com"


class App:
    """the running binary and its fake bank."""

    def __init__(self, folder: Path) -> None:
        self.plaid, self.folder = FakePlaid(), folder
        with socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.port = probe.getsockname()[1]
        self.env = self.settings(folder) | {"PLAID_TEST_URL": self.plaid.start(), "PORT": str(self.port)}
        self.host, self.cookie, self.secret = HOST, "", ""
        self.start()
        self.enroll()
        self.sign_in()

    @staticmethod
    def settings(folder: Path) -> dict[str, str]:
        """a complete set of good settings."""
        return {
            "SPROUT_KEY": "ab" * 32, "PLAID_CLIENT_ID": "test-client", "PLAID_SECRET": "test-secret",
            "PUBLIC_URL": f"https://{HOST}", "ALLOWED_LOGINS": LOGIN, "DATA_DIR": str(folder),
            "PATH": "/usr/bin:/bin", "TZ": "America/New_York",
            # no nightly run in the middle of a test
            "SYNC_TIME": "23:59",
        }

    def command(self, *words: str, typed: str = "") -> tuple[int, str]:
        """runs one of the terminal commands next to the running app."""
        done = run([str(BINARY), *words], env=self.env, input=typed, stdout=PIPE, stderr=STDOUT, text=True, timeout=20)
        return done.returncode, done.stdout

    def enroll(self, login: str = LOGIN) -> None:
        """sets up an authenticator the way a person does, reading the key off the screen."""
        process = Popen([str(BINARY), "enroll", login], env=self.env, stdin=PIPE, stdout=PIPE, stderr=STDOUT, text=True)
        assert process.stdin and process.stdout
        for line in process.stdout:
            if line.startswith("Secret key: "):
                self.secret = line.removeprefix("Secret key: ").strip()
                break
        # the code before this one still counts, which leaves the current one for signing in
        log = process.communicate(code(self.secret, -1) + "\n")[0]
        assert process.returncode == 0, log

    def sign_in(self, typed: str = "") -> None:
        """signs in and keeps the cookie."""
        body = dumps({"code": typed or code(self.secret)})
        status, text, headers = self.raw("POST", "/api/signin", self.owner("POST"), body)
        assert status == 200, text
        self.cookie = headers["Set-Cookie"].split(";")[0]

    def owner(self, method: str = "GET") -> dict[str, str]:
        """the headers the owner's browser and tailscale send."""
        headers = {"Host": self.host, "Tailscale-User-Login": LOGIN, "Cookie": self.cookie}
        if method == "POST":
            scheme = "http" if self.host.startswith("localhost") else "https"
            headers |= {"Origin": f"{scheme}://{self.host}", "Content-Type": "application/json"}
        return headers

    def start(self) -> None:
        """launches the binary and waits until it answers."""
        self.process = Popen([str(BINARY)], env=self.env, stdout=PIPE, stderr=STDOUT, text=True)
        for _ in range(100):
            try:
                if self.raw("GET", "/healthz", {})[0] == 200:
                    return
            except OSError:
                sleep(0.05)
        raise RuntimeError("❌ ERROR: the app never started")

    def stop(self) -> str:
        """ends the binary and returns its log."""
        self.process.terminate()
        return self.process.communicate()[0]

    def raw(self, method: str, path: str, headers: dict[str, str], body: str | None = None) -> tuple[int, str, Any]:
        """one request with exactly these headers."""
        link = HTTPConnection("127.0.0.1", self.port, timeout=30)
        link.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
        for name, value in headers.items():
            link.putheader(name, value)
        if body is not None:
            link.putheader("Content-Length", str(len(body.encode())))
        link.endheaders(None if body is None else body.encode())
        response = link.getresponse()
        return response.status, response.read().decode(), response.headers

    def get(self, path: str) -> Any:
        """reads json as the owner."""
        status, text, _ = self.raw("GET", path, self.owner())
        assert status == 200, text
        return loads(text)

    def post(self, path: str, body: dict[str, Any], expect: int = 200) -> Any:
        """changes something as the owner."""
        status, text, _ = self.raw("POST", path, self.owner("POST"), dumps(body))
        assert status == expect, text
        return loads(text)

    def connect(self, item: str, masks: list[str], expect: int = 200) -> Any:
        """links a bank the way the page does, and waits for its first sync."""
        self.post("/api/link/token", {"bank": ""})
        answer = self.post("/api/link/finish", {
            "public_token": f"public-{item}", "institution_id": f"ins-{item[:4]}", "name": f"{item} bank",
            "masks": masks}, expect)
        for _ in range(100):
            if expect != 200 or any(b["id"] == item and b["synced_at"] for b in self.get("/api/accounts")["banks"]):
                break
            sleep(0.05)
        return answer

    def sql(self, query: str) -> list[Any]:
        """works straight on the database, which takes the key."""
        key = digest(bytes.fromhex(self.env["SPROUT_KEY"]), b"database", "sha256").hex()
        file = self.folder / ("sprout-demo.db" if self.env.get("DEMO") == "on" else "sprout-production.db")
        script = f""".bail on\nPRAGMA key = "x'{key}'";\n.timeout 5000\n.mode json\n{query};\n"""
        done = run(["sqlcipher", str(file)], input=script, capture_output=True, text=True, timeout=20)
        assert done.returncode == 0, done.stderr
        # setting the key answers "ok" on a line of its own
        rows = done.stdout.removeprefix("ok\n").strip()
        return [tuple(row.values()) for row in loads(rows)] if rows else []


def refused_start(folder: Path, change: dict[str, str]) -> str:
    """starts the app with something wrong, and returns how it explains stopping."""
    env = App.settings(folder) | change
    process = Popen([str(BINARY)], env=env, stdout=PIPE, stderr=STDOUT, text=True)
    log = process.communicate(timeout=5)[0]
    assert process.returncode == 1, log
    return log


@fixture
def app(tmp_path: Path) -> Iterator[App]:
    """a fresh app with a checking account, a savings account and a card."""
    app = App(tmp_path)
    app.plaid.accounts = {
        "checkingbank": [account("chk", "Checking", "1111", "depository", "checking", 4000.10),
                         account("sav", "Savings", "2222", "depository", "savings", 1000)],
        "visabank": [account("visa", "Visa", "3333", "credit", "credit card", 600.55)],
    }
    yield app
    app.stop()


def both(app: App) -> None:
    """connects both banks."""
    app.connect("checkingbank", ["1111", "2222"])
    app.connect("visabank", ["3333"])


def recent(app: App) -> list[Any]:
    """every stored transaction with how it counts."""
    return app.sql("SELECT id, kind, category FROM ledger ORDER BY id")


def test_card_payment_counts_once(app: App) -> None:
    """the purchase is spending, and paying the card is not."""
    app.plaid.add("checkingbank", added=[tx("pay-out", "chk", 80, 0, "Visa Payment", "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT")])
    app.plaid.add("visabank", added=[
        tx("food", "visa", 80, 0, "Grocer", "FOOD_AND_DRINK_GROCERIES"),
        tx("pay-in", "visa", -80, 0, "Payment", "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT")])
    both(app)
    home = app.get("/api/home")
    assert home["spent"] == 8000
    assert (home["cash"], home["owed"], home["net_worth"]) == (500010, 60055, 439955)
    assert home["review"] == []
    lines = {line["id"]: line for line in app.get("/api/activity")["lines"]}
    assert set(lines) == {"pay-out", "food"}
    out = lines["pay-out"]
    assert (out["kind"], out["from"]["name"], out["to"]["name"]) == ("move", "Checking", "Visa")


def test_same_amount_from_two_accounts_asks(app: App) -> None:
    """a payment that could have come from either account needs an answer, and it sticks."""
    kind = "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT"
    app.plaid.add("checkingbank", added=[tx("a", "chk", 500, 1, "Pay", kind), tx("b", "sav", 500, 0, "Pay", kind)])
    app.plaid.add("visabank", added=[tx("c", "visa", -500, 0, "Payment", kind)])
    both(app)
    [item] = app.get("/api/home")["review"]
    assert (item["type"], item["from"]["name"], item["to"]["name"]) == ("transfer", "Savings", "Visa")
    pair = {"out_id": item["out_id"], "in_id": item["in_id"]}
    app.post("/api/transfer", {**pair, "same": False})
    app.post("/api/sync", {})
    # with savings ruled out, checking is the only one left
    assert app.get("/api/home")["review"] == []
    assert app.sql("SELECT out_id, in_id, status FROM transfers ORDER BY 1") == [("a", "c", "matched"), ("b", "c", "rejected")]
    app.post("/api/transfer", {**pair, "same": True}, expect=409)


def test_confirming_a_suggestion_sticks(app: App) -> None:
    """one-sided evidence counts as spending until you say it was a transfer."""
    app.plaid.add("checkingbank", added=[tx("o", "chk", 50, 0, "Bill", "GENERAL_SERVICES_OTHER_GENERAL_SERVICES")])
    app.plaid.add("visabank", added=[tx("i", "visa", -50, 0, "Payment", "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT")])
    both(app)
    assert app.get("/api/home")["spent"] == 5000
    app.post("/api/transfer", {"out_id": "o", "in_id": "i", "same": True})
    app.post("/api/sync", {})
    home = app.get("/api/home")
    assert (home["spent"], home["review"]) == (0, [])


def test_refunds_income_and_strays(app: App) -> None:
    """refunds shrink their group, pay is income, and unexplained deposits count as neither."""
    app.plaid.add("checkingbank", added=[
        tx("pay", "chk", -2100, 0, "Employer", "INCOME_SALARY"),
        tx("odd", "chk", -40, 0, "Mystery", "OTHER_OTHER"),
        tx("venmo", "chk", 30, 20, "Venmo", "TRANSFER_OUT_TRANSFER_OUT_FROM_APPS"),
        tx("save", "chk", 75, 20, "Brokerage", "TRANSFER_OUT_INVESTMENT_AND_RETIREMENT_FUNDS")])
    app.plaid.add("visabank", added=[
        tx("shirt", "visa", 60, 0, "Shop", "GENERAL_MERCHANDISE_CLOTHING_AND_ACCESSORIES"),
        tx("back", "visa", -25.5, 0, "Shop", "GENERAL_MERCHANDISE_CLOTHING_AND_ACCESSORIES")])
    both(app)
    home = app.get("/api/home")
    assert (home["spent"], home["income"]) == (3450, 210000)
    assert [(g["slug"], g["total"]) for g in home["groups"]] == [("shopping", 3450)]
    assert {item["id"]: item["type"] for item in home["review"]} == {"odd": "uncategorized", "venmo": "one_sided"}


def test_rules_and_own_choices(app: App) -> None:
    """one choice can cover a merchant, past and future, without undoing other choices."""
    app.plaid.add("visabank", added=[
        tx("m1", "visa", 10, 0, "Microcenter", "GENERAL_MERCHANDISE_ELECTRONICS"),
        tx("m2", "visa", 20, 0, "Microcenter", "GENERAL_MERCHANDISE_ELECTRONICS")])
    app.connect("visabank", ["3333"])
    app.post("/api/category", {"ids": ["m2"], "category": "shopping.gifts"})
    app.post("/api/category", {"ids": ["m1"], "category": "shopping.homelab", "always": True})
    app.plaid.add("visabank", added=[tx("m3", "visa", 30, 0, "Microcenter", "GENERAL_MERCHANDISE_ELECTRONICS")])
    app.post("/api/sync", {})
    assert [row[2] for row in recent(app)] == ["shopping.homelab", "shopping.gifts", "shopping.homelab"]
    app.post("/api/category", {"ids": ["m1"], "category": "nope.nope"}, expect=400)
    app.post("/api/category", {"ids": ["gone"], "category": "food.out"}, expect=404)


def test_calling_a_match_spending_undoes_it(app: App) -> None:
    """a wrong match can be corrected, and doesn't come back."""
    app.plaid.add("checkingbank", added=[tx("o", "chk", 50, 0, "X", "TRANSFER_OUT_ACCOUNT_TRANSFER")])
    app.plaid.add("visabank", added=[tx("i", "visa", -50, 0, "Y", "LOAN_PAYMENTS_CREDIT_CARD_PAYMENT")])
    both(app)
    assert app.get("/api/home")["spent"] == 0
    app.post("/api/category", {"ids": ["o"], "category": "food.out"})
    app.post("/api/sync", {})
    assert app.get("/api/home")["spent"] == 5000


def test_pending_settles_without_doubling(app: App) -> None:
    """a settled purchase replaces its pending version and keeps your category."""
    app.plaid.add("visabank", added=[tx("p", "visa", 20, 0, "Diner", "FOOD_AND_DRINK_RESTAURANT", pending=True)])
    app.connect("visabank", ["3333"])
    app.post("/api/category", {"ids": ["p"], "category": "fun.out"})
    app.plaid.add("visabank", removed=["p"], added=[
        tx("q", "visa", 24, 0, "Diner", "FOOD_AND_DRINK_RESTAURANT", pending_transaction_id="p")])
    app.post("/api/sync", {})
    assert recent(app) == [("q", "spend", "fun.out")]
    assert app.get("/api/home")["spent"] == 2400


def test_paging_restarts_when_data_shifts(app: App) -> None:
    """plaid can change its mind halfway, and nothing is lost or doubled."""
    app.plaid.shift_once = True
    for page in range(3):
        app.plaid.add("visabank", added=[tx(f"t{page}", "visa", 1, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    assert len(recent(app)) == 3
    cursors = [body.get("cursor") for path, body in app.plaid.requests if path == "/transactions/sync"]
    assert cursors == [None, "1", None, "1", "2"]


def test_waits_for_history(app: App) -> None:
    """an empty first answer isn't mistaken for the end of the data."""
    app.plaid.ready = False
    app.plaid.add("visabank", added=[tx("t", "visa", 1, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    assert (recent(app), app.get("/api/home")["banks"][0]["complete"]) == ([], False)
    app.plaid.ready = True
    app.post("/api/sync", {})
    assert (len(recent(app)), app.get("/api/home")["banks"][0]["complete"]) == (1, True)


def test_broken_login_keeps_data_and_recovers(app: App) -> None:
    """a bank that wants a new sign-in keeps its history and can be repaired in place."""
    app.plaid.add("visabank", added=[tx("t", "visa", 1, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    app.plaid.errors["visabank"] = "ITEM_LOGIN_REQUIRED"
    assert app.post("/api/sync", {}) == {"updated": 0, "failed": 1}
    [bank] = app.get("/api/home")["banks"]
    assert (bank["status"], len(recent(app))) == ("needs_login", 1)
    app.post("/api/link/token", {"bank": "visabank"})
    path, body = app.plaid.requests[-1]
    assert body["access_token"] == "access-visabank" and "products" not in body
    app.plaid.errors.clear()
    app.post("/api/link/finish", {"public_token": "ignored"})
    sleep(0.5)
    assert app.get("/api/home")["banks"][0]["status"] == "ok"
    assert len(app.sql("SELECT * FROM items")) == 1


def test_same_bank_twice_is_refused(app: App) -> None:
    """linking the same accounts again would double every purchase."""
    app.connect("visabank", ["3333"])
    answer = app.connect("visabank", ["3333"], expect=409)
    assert "already connected" in answer["error"]


def test_disconnect_keeps_history(app: App) -> None:
    """the token goes away, the past stays, and balances stop counting."""
    app.plaid.add("visabank", added=[tx("t", "visa", 9, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    app.post("/api/disconnect", {"bank": "visabank"})
    assert app.plaid.requests[-1][0] == "/item/remove"
    assert app.sql("SELECT token, status FROM items") == [("", "disconnected")]
    home = app.get("/api/home")
    assert (home["spent"], home["owed"]) == (900, 0)
    app.post("/api/disconnect", {"bank": "visabank"}, expect=404)


def test_only_the_owner_gets_in(app: App) -> None:
    """every wrong login, address or origin is turned away."""
    good = app.owner()
    assert app.raw("GET", "/api/home", good)[0] == 200
    assert app.raw("GET", "/api/home", {"Host": HOST, "Cookie": app.cookie})[0] == 403
    assert app.raw("GET", "/", {**good, "Tailscale-User-Login": "dad@example.com"})[0] == 403
    assert app.raw("GET", "/api/home", {**good, "Host": "evil.example"})[0] == 403
    post = {**good, "Origin": f"https://{HOST}", "Content-Type": "application/json"}
    assert app.raw("POST", "/api/sync", post, "{}")[0] == 200
    assert app.raw("POST", "/api/sync", {**post, "Origin": "https://evil.example"}, "{}")[0] == 403
    assert app.raw("POST", "/api/sync", {**post, "Content-Type": "text/plain"}, "{}")[0] == 403
    assert app.raw("POST", "/api/sync", good | {"Content-Type": "application/json"}, "{}")[0] == 403
    assert app.raw("POST", "/api/sync", post, "not json")[0] == 400
    assert app.raw("GET", "/nope", good)[0] == 404
    assert app.raw("DELETE", "/api/home", good)[0] == 405
    for path, plaid_allowed in [("/", False), ("/connect", True)]:
        assert ("cdn.plaid.com" in app.raw("GET", path, good)[2]["Content-Security-Policy"]) == plaid_allowed


def test_asks_plaid_for_transactions_only(app: App) -> None:
    """no product that shows account numbers or moves money is ever requested."""
    app.post("/api/link/token", {"bank": ""})
    [(_, body)] = app.plaid.requests
    assert body["products"] == ["transactions"]
    assert body["transactions"] == {"days_requested": 730}
    assert body["redirect_uri"] == f"https://{HOST}/connect"
    assert not [key for key in body if "consent" in key or "optional" in key]


def test_secrets_stay_out_of_disk_log_and_api(app: App) -> None:
    """the bank token is encrypted, and nothing secret is printed or sent to the browser."""
    app.connect("visabank", ["3333"])
    seen = dumps([app.get("/api/home"), app.get("/api/accounts")])
    log = app.stop()
    disk = b"".join(file.read_bytes() for file in app.folder.iterdir())
    for secret in ["access-visabank", "test-secret"]:
        assert secret.encode() not in disk
        assert secret not in log + seen
    app.start()


def test_survives_restart_and_wrong_key(app: App) -> None:
    """data is still there after a restart, and a changed key stops the start without losing it."""
    app.plaid.add("visabank", added=[tx("t", "visa", 1, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    app.stop()
    assert "SPROUT_KEY" in refused_start(app.folder, {"SPROUT_KEY": "cd" * 32})
    app.start()
    assert len(recent(app)) == 1
    assert app.post("/api/sync", {}) == {"updated": 1, "failed": 0}


def test_nightly_run_happens_by_itself(app: App) -> None:
    """once the sync time has passed, new purchases arrive without anyone asking."""
    app.connect("visabank", ["3333"])
    app.stop()
    app.plaid.add("visabank", added=[tx("t", "visa", 1, 0, "A", "FOOD_AND_DRINK_COFFEE")])
    app.env["SYNC_TIME"] = "00:00"
    app.start()
    deadline = time() + 5
    while not recent(app) and time() < deadline:
        sleep(0.1)
    assert len(recent(app)) == 1
    assert app.sql("SELECT COUNT(*) FROM meta WHERE key = 'nightly'") == [(1,)]


def test_dates_amounts_categories_and_sorting(app: App) -> None:
    """each filter narrows the list and the total together, and every order is whole."""
    app.plaid.add("visabank", added=[
        tx("a", "visa", 5, 1, "banana", "FOOD_AND_DRINK_COFFEE"),
        tx("b", "visa", 40.5, 400, "Cherry", "FOOD_AND_DRINK_GROCERIES"),
        tx("c", "visa", -20, 200, "Apple", "FOOD_AND_DRINK_GROCERIES")])
    app.connect("visabank", ["3333"])
    day = lambda ago: (TODAY - timedelta(days=ago)).isoformat()
    every = f"from={day(400)}"

    def ids(query: str) -> str:
        return "".join(line["id"] for line in app.get(f"/api/activity?{query}")["lines"])

    # both ends count, and either can stay open
    assert ids(every) == "acb"
    assert ids(f"from={day(400)}&to={day(200)}") == "cb"
    assert ids(f"to={day(201)}") == "b"
    assert ids(f"q=an&to={day(2)}") == ""
    # amounts go by size, so a refund fits too
    assert ids(f"{every}&min=20") == "cb"
    assert ids(f"{every}&min=5&max=20.00") == "ac"
    assert ids(f"{every}&max=40.49") == "ac"
    assert ids(f"{every}&group=food&category=food.coffee") == "a"
    assert app.get(f"/api/activity?{every}&min=20")["spent"] == 2050
    orders = {"oldest": "bca", "largest": "bca", "smallest": "acb", "name": "cab", "day; DROP TABLE x": "acb"}
    for name, order in orders.items():
        assert ids(f"{every}&sort={quote(name)}") == order, name


def test_search_filters_and_csv(app: App) -> None:
    """search treats symbols as text, and the csv holds everything safely."""
    app.plaid.add("visabank", added=[
        tx("a", "visa", 5, 0, "100% Juice", "FOOD_AND_DRINK_COFFEE"),
        tx("b", "visa", 6, 400, "=cmd()", "FOOD_AND_DRINK_GROCERIES")])
    app.connect("visabank", ["3333"])
    assert [line["id"] for line in app.get("/api/activity?q=0%25")["lines"]] == ["a"]
    assert [line["id"] for line in app.get("/api/activity?q=cmd&group=food")["lines"]] == ["b"]
    assert app.get("/api/activity?group=home")["lines"] == []
    status, text, _ = app.raw("GET", "/api/export.csv", app.owner())
    assert status == 200
    assert f'{TODAY.isoformat()},"100% Juice","Visa",5.00,"USD","food.coffee",spend,""' in text
    assert "\"'=cmd()\"" in text


def test_bad_settings_stop_the_start(tmp_path: Path) -> None:
    """a missing or unsafe setting is explained instead of guessed."""
    for change, expected in [({"SPROUT_KEY": "short"}, "SPROUT_KEY"), ({"PUBLIC_URL": "http://x"}, "PUBLIC_URL"),
                             ({"ALLOWED_LOGINS": ","}, "ALLOWED_LOGINS"), ({"PLAID_SECRET": ""}, "PLAID_SECRET"),
                             ({"PLAID_TEST_URL": "https://evil.example"}, "127.0.0.1")]:
        assert expected in refused_start(tmp_path, change)
