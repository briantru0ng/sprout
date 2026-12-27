"""people with a space of their own: separate data, plaid accounts and authenticators."""
from test_app import LOGIN, App, app, refused_start  # noqa: F401
from fake_plaid import account, tx
from fake_ollama import FakeOllama
from authenticator import code, wrong
from urllib.parse import quote
from shutil import which
from json import dumps, loads
from pathlib import Path
from typing import Any
from time import sleep
from hmac import digest
from pytest import mark

MOM, DAD = "mom@example.com", "dad@example.com"
READS = ["me", "home", "activity", "plan", "trends", "worth", "forecast", "accounts", "ai", "categories", "goals", "loans", "loan/payees"]


class Person:
    """someone with a separate space, using the same server from their own device."""

    def __init__(self, app: App, login: str) -> None:
        self.app, self.login, self.cookie, self.secret = app, login, "", ""

    def ask(self, method: str, path: str, body: Any = None, **extra: str) -> tuple[int, str]:
        """one request from this person's browser, keeping any cookie it's given."""
        headers = {**self.app.owner(method), "Tailscale-User-Login": self.login, "Cookie": self.cookie, **extra}
        status, text, got = self.app.raw(method, path, headers, None if body is None else dumps(body))
        if got["Set-Cookie"]:
            self.cookie = got["Set-Cookie"].split(";")[0]
        return status, text

    def get(self, path: str) -> Any:
        """reads json."""
        status, text = self.ask("GET", path)
        assert status == 200, text
        return loads(text)

    def post(self, path: str, body: dict[str, Any], expect: int = 200) -> Any:
        """changes something."""
        status, text = self.ask("POST", path, body)
        assert status == expect, text
        return loads(text)

    def set_up(self) -> None:
        """scans the code and signs in, with nobody at the server."""
        self.secret = self.post("/api/setup/start", {})["secret"]
        # the code before this one still counts, which leaves the current one for later
        self.post("/api/setup/finish", {"code": code(self.secret, -1)})

    def add_keys(self) -> None:
        """makes a plaid account and enters its keys."""
        client = self.login.split("@")[0] + "client"
        self.app.plaid.keys[client] = client + "secret"
        self.post("/api/plaid", {"client": client, "secret": client + "secret"})

    def finish_link(self, item: str, institution: str = "ins") -> None:
        """comes back from the bank, and waits for the first sync."""
        self.post("/api/link/finish", {"public_token": f"public-{item}", "institution_id": institution, "name": item, "masks": []})
        for _ in range(100):
            if any(bank["id"] == item and bank["synced_at"] for bank in self.get("/api/accounts")["banks"]):
                return
            sleep(0.05)
        raise AssertionError("the bank never synced")

    def file(self) -> Path:
        """this person's database."""
        name = digest(b"\xab" * 32, f"space:{self.login}".encode(), "sha256").hex()[:16]
        return self.app.folder / f"sprout-production-{name}.db"


def family(app: App, logins: str = f"{MOM},{DAD}") -> tuple[Person, Person]:
    """adds two people the way the readme says: a setting and a restart."""
    app.stop()
    app.env["SEPARATE_LOGINS"] = logins
    app.start()
    return Person(app, MOM), Person(app, DAD)


def bank(app: App, item: str, shop: str, dollars: float) -> None:
    """makes up a bank with one purchase."""
    app.plaid.accounts[item] = [account(f"{item}-acc", f"{item} card", "9999", "depository", "checking", dollars * 10)]
    app.plaid.add(item, added=[tx(f"{item}-tx", f"{item}-acc", dollars, 0, shop, "FOOD_AND_DRINK_COFFEE")])


def ready(app: App) -> tuple[Person, Person]:
    """two people, each with one bank, next to the owner with theirs."""
    mom, dad = family(app)
    for person, item, shop, dollars in [(mom, "mombank", "Momcafe", 11), (dad, "dadbank", "Daddiner", 22)]:
        bank(app, item, shop, dollars)
        person.set_up()
        person.add_keys()
        person.post("/api/link/token", {"bank": ""})
        person.finish_link(item)
    app.plaid.add("visabank", added=[tx("own-tx", "visa", 33, 0, "Ownerdeli", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    return mom, dad


def test_each_person_sees_only_their_own(app: App) -> None:
    """no address shows anything from another space, whoever asks."""
    mom, dad = ready(app)
    marks = {"mom": ["momcafe", "mombank"], "dad": ["daddiner", "dadbank"], "own": ["ownerdeli", "visabank"]}
    owner = Person(app, LOGIN)
    owner.cookie = app.cookie
    for name, person, spent in [("mom", mom, 1100), ("dad", dad, 2200), ("own", owner, 3300)]:
        assert person.get("/api/home")["spent"] == spent
        pages = [person.ask("GET", f"/api/{path}")[1] for path in READS] + [person.ask("GET", "/api/export.csv")[1]]
        everything = " ".join(pages).lower()
        for whose, words in marks.items():
            assert all((word in everything) == (whose == name) for word in words), (name, whose)
        for other in ["Momcafe", "Daddiner", "Ownerdeli"]:
            found = person.ask("GET", f"/api/activity?q={other}")[1].lower()
            assert (f'"{other.lower()}"' in found) == (other.lower() in marks[name]), (name, other)


def test_plans_and_health_savings_stay_in_their_space(app: App) -> None:
    """healthequity goes through that person's own plaid keys, and a plan is only theirs."""
    mom, dad = family(app)
    app.plaid.accounts["health"] = [account("hsa", "HSA", "4444", "depository", "hsa", 1234.56)]
    for person in (mom, dad):
        person.set_up()
    mom.post("/api/link/token", {"bank": "", "only": "balance"}, 409)
    mom.add_keys()
    mom.post("/api/link/token", {"bank": "", "only": "balance"})
    mom.finish_link("health", "ins_133453")
    before = dad.get("/api/forecast")
    mom.post("/api/forecast/accounts", {"off": ["hsa"]})
    assert [one["on"] for one in mom.get("/api/forecast")["accounts"]] == [False]
    assert dad.get("/api/forecast") == before and before["accounts"] == []
    dad.post("/api/forecast/accounts", {"off": ["hsa"]}, 400)


def test_ids_from_another_space_do_nothing(app: App) -> None:
    """knowing someone's ids is no way in, and changes nothing of theirs."""
    mom, dad = ready(app)
    before = dad.get("/api/activity"), dad.get("/api/accounts"), dad.get("/api/plan")
    mom.post("/api/category", {"ids": ["dadbank-tx"], "category": "home.household", "always": True}, 404)
    mom.post("/api/disconnect", {"bank": "dadbank"}, 404)
    mom.post("/api/link/token", {"bank": "dadbank"}, 404)
    assert mom.ask("POST", "/api/account/type", {"account": "dadbank-acc", "type": "savings"})[0] >= 400
    assert mom.ask("POST", "/api/goal", {"name": "x", "target": 100, "by": None, "parts": [{"account": "dadbank-acc", "amount": 1}]})[0] == 400
    mom.post("/api/limit", {"group": "food", "amount": 500})
    assert (dad.get("/api/activity"), dad.get("/api/accounts"), dad.get("/api/plan")) == before


def test_sessions_and_codes_stay_in_their_space(app: App) -> None:
    """a cookie or a code from one person is worthless with another's login."""
    mom, dad = ready(app)
    thief = Person(app, DAD)
    thief.cookie = mom.cookie
    assert thief.ask("GET", "/api/home")[0] == 401
    thief.login, thief.cookie = LOGIN, dad.cookie
    assert thief.ask("GET", "/api/home")[0] == 401
    dad.cookie = ""
    dad.post("/api/signin", {"code": code(mom.secret)}, 400)
    dad.post("/api/signin", {"code": code(dad.secret)})
    assert dad.get("/api/home")["spent"] == 2200


def test_signing_in_by_email_on_any_family_device(app: App) -> None:
    """the email picks the account, whoever's device it is, and the session stays on that device."""
    mom, dad = ready(app)
    tablet = Person(app, LOGIN)
    for person, spent in [(mom, 1100), (dad, 2200)]:
        tablet.post("/api/signin", {"email": f" {person.login.upper()} ", "code": code(person.secret, 1)})
        assert tablet.get("/api/me") == {"login": person.login}
        assert tablet.get("/api/home")["spent"] == spent
    # the last sign-in was dad's, so changing the account in the cookie leads nowhere
    account, token = tablet.cookie.split("=")[1].split(".")
    assert bytes.fromhex(account).decode() == DAD
    forged = Person(app, LOGIN)
    for login in [MOM, LOGIN, "stranger@example.com"]:
        forged.cookie = f"__Host-sprout={login.encode().hex()}.{token}"
        assert forged.ask("GET", "/api/home")[0] == 401
    # a stolen cookie is no use on someone else's device, dad's own included
    thief = Person(app, DAD)
    thief.cookie = tablet.cookie
    assert thief.ask("GET", "/api/home")[0] == 401
    assert Person(app, "stranger@example.com").ask("POST", "/api/signin", {"email": DAD, "code": code(dad.secret)})[0] == 403


def test_signing_in_gives_nothing_away(app: App) -> None:
    """an unknown email, one not set up and a wrong code look the same from another device."""
    mom, dad = family(app)
    mom.set_up()
    tablet = Person(app, LOGIN)
    said = {tablet.post("/api/signin", {"email": email, "code": wrong(mom.secret)}, 400)["error"]
            for email in [MOM, DAD, "stranger@example.com"]}
    assert len(said) == 1
    # another person's device can't claim a space that's still empty
    app.post("/api/setup/start", {"email": DAD}, 403)
    mom.post("/api/setup/start", {"email": DAD, "code": wrong(mom.secret)}, 400)
    assert loads(dad.ask("GET", "/api/home")[1])["setup"] is True
    # wrong codes count against the account, from any device
    for _ in range(4):
        tablet.ask("POST", "/api/signin", {"email": MOM, "code": wrong(mom.secret)})
    assert mom.ask("POST", "/api/signin", {"email": MOM, "code": code(mom.secret)})[0] == 429


def test_moving_phones_from_a_borrowed_device(app: App) -> None:
    """it changes the account signed in, never the device owner's."""
    mom, dad = family(app)
    mom.set_up()
    dad.set_up()
    borrowed = Person(app, DAD)
    borrowed.post("/api/signin", {"email": MOM, "code": code(mom.secret)})
    new = borrowed.post("/api/setup/start", {"code": code(mom.secret, 1)})["secret"]
    borrowed.post("/api/setup/finish", {"code": code(new, -1)})
    assert borrowed.get("/api/me") == {"login": MOM} and dad.get("/api/me") == {"login": DAD}
    assert mom.ask("GET", "/api/home")[0] == 401
    mom.post("/api/signin", {"code": code(new)})


def test_two_people_can_link_at_once(app: App) -> None:
    """each sign-in ends in the space and plaid account it began in."""
    mom, dad = family(app)
    for person, item in [(mom, "mombank"), (dad, "dadbank")]:
        bank(app, item, item, 5)
        person.set_up()
        person.add_keys()
    first, second = (person.post("/api/link/token", {"bank": ""})["token"] for person in (mom, dad))
    assert (mom.get("/api/link/pending")["token"], dad.get("/api/link/pending")["token"]) == (first, second)
    dad.finish_link("dadbank")
    mom.finish_link("mombank")
    assert app.plaid.linked == {"dadbank": "dadclient", "mombank": "momclient"}
    assert [b["id"] for b in mom.get("/api/accounts")["banks"]] == ["mombank"]
    assert app.get("/api/accounts")["banks"] == []


def test_plaid_keys_are_checked_and_never_shown(app: App) -> None:
    """a bad key isn't saved, and a good one doesn't come back out."""
    mom, _ = family(app)
    mom.set_up()
    assert mom.get("/api/accounts")["plaid"]["ready"] is False
    assert "Plaid keys" in mom.post("/api/link/token", {"bank": ""}, 409)["error"]
    for keys in [{"client": "momclient", "secret": "nope"}, {"client": "test-client", "secret": "test-secret"}]:
        assert mom.ask("POST", "/api/plaid", keys)[0] in (400, 502)
    assert mom.get("/api/accounts")["plaid"]["ready"] is False
    mom.add_keys()
    assert mom.get("/api/accounts")["plaid"] == {"ready": True, "own": True, "env": "production", "redirect": f"https://{app.host}/connect"}
    # the main space takes its keys from the settings
    app.post("/api/plaid", {"client": "a", "secret": "b"}, 403)
    bank(app, "mombank", "Momcafe", 5)
    mom.post("/api/link/token", {"bank": ""})
    mom.finish_link("mombank")
    # a new secret is fine, but another account couldn't use the banks already connected
    app.plaid.keys |= {"momclient": "newsecret", "other": "othersecret"}
    mom.post("/api/plaid", {"client": "other", "secret": "othersecret"}, 409)
    mom.post("/api/plaid", {"client": "momclient", "secret": "newsecret"})
    assert mom.post("/api/sync", {}) == {"updated": 1, "failed": 0}
    shown = " ".join(mom.ask("GET", f"/api/{path}")[1] for path in READS)
    log = app.stop()
    disk = b"".join(file.read_bytes() for file in app.folder.iterdir())
    for secret in ["momclientsecret", "newsecret", mom.secret]:
        assert secret not in shown and secret not in log and secret.encode() not in disk
    assert MOM.encode() not in disk and not any("mom" in file.name for file in app.folder.iterdir())
    app.start()


def test_setup_happens_once(app: App) -> None:
    """a tailscale login alone can claim an empty space, and never one in use."""
    mom, dad = family(app)
    status, text = mom.ask("GET", "/api/home")
    assert (status, loads(text)["setup"]) == (401, True)
    mom.post("/api/setup/finish", {"code": "123456"}, 410)
    assert mom.ask("POST", "/api/setup/start", {}, Origin="https://evil.example")[0] == 403
    assert Person(app, "stranger@example.com").ask("POST", "/api/setup/start", {})[0] == 403
    app.post("/api/setup/start", {}, 403)
    setup = mom.post("/api/setup/start", {})
    assert setup["address"].startswith(f"otpauth://totp/Sprout:{quote(MOM)}?secret={setup['secret']}")
    # the other person's setup is another secret, and neither works for the other
    other = dad.post("/api/setup/start", {})["secret"]
    mom.post("/api/setup/finish", {"code": code(other)}, 400)
    assert mom.ask("GET", "/api/home")[0] == 401
    used = code(setup["secret"])
    mom.post("/api/setup/finish", {"code": used})
    mom.get("/api/home")
    mom.post("/api/setup/finish", {"code": used}, 410)
    # from now on it takes more than the login
    visitor = Person(app, MOM)
    assert "setup" not in loads(visitor.ask("GET", "/api/home")[1])
    visitor.post("/api/setup/start", {}, 403)
    visitor.post("/api/signin", {"code": used}, 400)


@mark.skipif(not which("qrencode"), reason="qrencode isn't installed")
def test_setup_draws_a_square_code(app: App) -> None:
    """the page gets every square, with the three corner marks scanners look for."""
    app.stop()
    app.env["PATH"] = f"{Path(which('qrencode') or '').parent}:{app.env['PATH']}"
    app.start()
    mom, _ = family(app)
    rows = mom.post("/api/setup/start", {})["squares"]
    assert len(rows) >= 21 and all(len(row) == len(rows) and set(row) <= {"0", "1"} for row in rows)
    corner = "1111111"
    assert rows[0].startswith(corner) and rows[0].endswith(corner) and rows[-1].startswith(corner)


def test_setup_runs_out(app: App) -> None:
    """too many wrong codes end a setup, and starting again works."""
    mom, _ = family(app)
    secret = mom.post("/api/setup/start", {})["secret"]
    for _ in range(10):
        mom.post("/api/setup/finish", {"code": wrong(secret)}, 400)
    mom.post("/api/setup/finish", {"code": code(secret)}, 410)
    mom.set_up()
    mom.get("/api/home")


def test_moving_to_a_new_phone(app: App) -> None:
    """it takes a session and a code from the old phone, and ends every other session."""
    mom, _ = family(app)
    mom.set_up()
    tablet = Person(app, MOM)
    tablet.post("/api/signin", {"code": code(mom.secret)})
    mom.post("/api/setup/start", {}, 400)
    mom.post("/api/setup/start", {"code": wrong(mom.secret)}, 400)
    new = mom.post("/api/setup/start", {"code": code(mom.secret, 1)})["secret"]
    # someone with only the login can't finish what was begun here
    Person(app, MOM).post("/api/setup/finish", {"code": code(new)}, 403)
    mom.post("/api/setup/finish", {"code": code(new, -1)})
    mom.get("/api/home")
    assert tablet.ask("GET", "/api/home")[0] == 401
    tablet.post("/api/signin", {"code": code(new)})


def test_the_server_can_replace_a_lost_phone(app: App) -> None:
    """the terminal commands reach the right space, and cancel a setup left open."""
    mom, dad = family(app)
    mom.set_up()
    dad.set_up()
    mom.post("/api/setup/start", {"code": code(mom.secret)})
    app.enroll(MOM)
    assert mom.ask("GET", "/api/home")[0] == 401 and dad.get("/api/home")
    mom.post("/api/signin", {"code": code(app.secret)})
    mom.post("/api/setup/finish", {"code": "123456"}, 410)
    status, text = app.command("unlock", MOM)
    assert status == 0, text
    status, text = app.command("enroll", "stranger@example.com")
    assert status == 1 and "SEPARATE_LOGINS" in text


def test_order_and_removal_dont_mix_people_up(app: App) -> None:
    """a space follows its login, and waits unchanged while that login is out of the list."""
    mom, dad = ready(app)
    app.stop()
    # each file has its own key, so one put in another's place doesn't open
    kept = mom.file().read_bytes()
    app.env["SEPARATE_LOGINS"] = f" {DAD.upper()} , {MOM}"
    app.start()
    assert (mom.get("/api/home")["spent"], dad.get("/api/home")["spent"]) == (1100, 2200)
    app.stop()
    app.env["SEPARATE_LOGINS"] = DAD
    app.start()
    assert mom.ask("GET", "/api/home")[0] == 403 and dad.get("/api/home")["spent"] == 2200
    app.stop()
    app.env["SEPARATE_LOGINS"] = f"{MOM},{DAD}"
    app.start()
    assert mom.get("/api/home")["spent"] == 1100
    app.stop()
    for file in app.folder.glob(dad.file().name + "*"):
        file.unlink()
    dad.file().write_bytes(kept)
    env = {key: app.env[key] for key in ["SEPARATE_LOGINS"]}
    assert DAD in refused_start(app.folder, env)
    dad.file().unlink()
    app.start()


def test_a_login_has_one_space(tmp_path: Path) -> None:
    """a login in both lists would be a guess about whose data to show."""
    assert "both" in refused_start(tmp_path, {"SEPARATE_LOGINS": f"{MOM},{LOGIN.upper()}"})
    many = ",".join(f"p{n}@example.com" for n in range(9))
    assert "at most 8" in refused_start(tmp_path, {"SEPARATE_LOGINS": many})
    assert list(tmp_path.iterdir()) == []


def test_nightly_covers_everyone(app: App) -> None:
    """one person's broken bank doesn't stop the others' nightly sync."""
    mom, dad = ready(app)
    app.stop()
    app.plaid.errors["mombank"] = "ITEM_LOGIN_REQUIRED"
    app.plaid.requests.clear()
    app.env["SYNC_TIME"] = "00:00"
    app.start()
    for _ in range(100):
        synced = {body["access_token"] for path, body in app.plaid.requests if path == "/accounts/get"}
        if {"access-dadbank", "access-visabank"} <= synced:
            break
        sleep(0.05)
    else:
        raise AssertionError(synced)
    assert mom.get("/api/accounts")["banks"][0]["status"] == "needs_login"
    assert dad.get("/api/accounts")["banks"][0]["status"] == "ok"


def test_each_space_picks_its_own_model(app: App) -> None:
    """one person's local model is used for their space only, and outlives a restart."""
    mom, dad = ready(app)
    ollama = FakeOllama()
    ollama.known = {"Pho Spot": "food.out"}
    app.plaid.add("mombank", added=[tx("pho", "mombank-acc", 5, 0, "Pho Spot", "OTHER_OTHER")])
    mom.post("/api/sync", {})
    url = ollama.start()
    mom.post("/api/ai", {"url": url, "model": "test-model"})
    for _ in range(250):
        if any(guess["merchant"] == "Pho Spot" for guess in mom.get("/api/home")["guesses"]):
            break
        sleep(0.1)
    else:
        raise AssertionError("mom's model never sorted anything")
    app.stop()
    app.start()
    assert mom.get("/api/ai")["url"] == url
    assert dad.get("/api/ai")["url"] == "" and app.get("/api/ai")["url"] == ""
    dad.post("/api/ask", {"question": "x"}, 404)
