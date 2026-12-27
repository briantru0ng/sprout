"""checks who gets in, what stays readable, and that the demo can't touch anything real."""
from test_app import BINARY, HOST, LOGIN, App, app, refused_start
from authenticator import code, wrong
from subprocess import PIPE, STDOUT, run
from fake_plaid import tx
from pathlib import Path
from json import loads
from pytest import mark

ADDRESSES = [
    ("GET", "/api/home"), ("GET", "/api/activity"), ("GET", "/api/accounts"), ("GET", "/api/ai"), ("GET", "/api/categories"), ("GET", "/api/goals"),
    ("GET", "/api/export.csv"), ("GET", "/api/link/pending"), ("GET", "/api/anything"), ("POST", "/api/sync"),
    ("POST", "/api/category"), ("POST", "/api/transfer"), ("POST", "/api/guesses"), ("POST", "/api/ask"),
    ("POST", "/api/link/token"), ("POST", "/api/link/finish"), ("POST", "/api/disconnect"), ("POST", "/api/signout"),
    ("POST", "/api/category/save"), ("POST", "/api/category/remove"), ("POST", "/api/goal"), ("POST", "/api/goal/remove")]


def again(app: App) -> None:
    """lets a code that was already used work again, instead of waiting 30 seconds."""
    app.sql("UPDATE authenticators SET last_step = 0")


def test_every_address_needs_a_session(app: App) -> None:
    """a tailscale login alone, even a forged one, sees nothing."""
    app.connect("visabank", ["3333"])
    calls = len(app.plaid.requests)
    cookie = app.cookie
    for bad in ["", f"__Host-sprout={'0' * 64}", "__Host-sprout=", "__Host-sprout=zz", f"{cookie}; {cookie}"]:
        app.cookie = bad
        for method, path in ADDRESSES:
            status, text, headers = app.raw(method, path, app.owner(method), "{}" if method == "POST" else None)
            assert (status, loads(text)) == (401, {"error": "Sign in to continue.", "login": LOGIN, "enrolled": True}), path
            assert "Set-Cookie" not in headers
    assert len(app.plaid.requests) == calls
    app.cookie = cookie
    assert len(app.get("/api/home")["banks"]) == 1


def test_codes_are_checked(app: App) -> None:
    """wrong, reused and old codes are refused, and the cookie is locked down."""
    app.cookie = ""
    good = code(app.secret)
    again(app)
    for bad in [wrong(app.secret), code(app.secret, -3), "", "000000x"]:
        app.post("/api/signin", {"code": bad}, 400)
    app.post("/api/signin", {"code": f"{good[:3]} {good[3:]}"})
    status, text, headers = app.raw("POST", "/api/signin", app.owner("POST"), f'{{"code":"{good}"}}')
    assert status == 400, "a code must work only once"
    again(app)
    status, text, headers = app.raw("POST", "/api/signin", app.owner("POST"), f'{{"code":"{good}"}}')
    name, *flags = headers["Set-Cookie"].split("; ")
    assert status == 200 and name.startswith("__Host-sprout=")
    assert set(flags) == {"Path=/", "HttpOnly", "SameSite=Strict", "Secure"}
    # the part before the dot only says which account it is
    token = name.split("=")[1].split(".")[1]
    assert token not in str(app.sql("SELECT * FROM sessions")) and token not in text
    # signing in is a change like any other, so it needs our own page too
    assert app.raw("POST", "/api/signin", {**app.owner("POST"), "Origin": "https://evil.example"}, "{}")[0] == 403


def test_guessing_gets_slower_and_slower(app: App) -> None:
    """after 5 wrong codes even the right one has to wait, restarts included."""
    app.cookie = ""
    bad = {"code": wrong(app.secret)}
    again(app)
    for _ in range(4):
        app.post("/api/signin", bad, 400)
    assert "15 minutes" in app.post("/api/signin", bad, 429)["error"]
    app.stop()
    app.start()
    app.post("/api/signin", {"code": code(app.secret)}, 429)
    # the wait ends, but the next wrong code doubles it
    app.sql("UPDATE authenticators SET locked_until = 0")
    assert "30 minutes" in app.post("/api/signin", bad, 429)["error"]
    assert "can try again" in app.command("unlock", LOGIN)[1]
    app.post("/api/signin", {"code": code(app.secret)})
    assert app.sql("SELECT failures FROM authenticators") == [(0,)]


def test_enrolling_again_replaces_the_old_phone(app: App) -> None:
    """a failed attempt changes nothing, and a finished one shuts the old phone out."""
    old = app.secret
    for typed in ["", "123\n", "nope\n\n12\n"]:
        status, text = app.command("enroll", LOGIN, typed=typed)
        assert status == 1 and "nothing was changed" in text
    app.get("/api/home")
    again(app)
    app.post("/api/signin", {"code": code(old)})
    app.enroll()
    assert app.raw("GET", "/api/home", app.owner())[0] == 401
    app.post("/api/signin", {"code": code(old)}, 400)
    app.sign_in()
    app.get("/api/home")
    # the secret is for the terminal only
    assert app.secret not in app.stop()
    status, text = app.command("enroll", "dad@example.com")
    assert status == 1 and "ALLOWED_LOGINS" in text
    assert app.command("unlock")[0] == 1
    app.start()


@mark.parametrize("change", ["used_at = used_at - 3600", "created_at = created_at - 43200"])
def test_sessions_run_out(app: App, change: str) -> None:
    """an idle hour ends a session, and so do twelve hours of any kind."""
    app.sql("UPDATE sessions SET used_at = used_at - 3500")
    app.get("/api/home")
    app.sql(f"UPDATE sessions SET {change}")
    assert app.raw("GET", "/api/home", app.owner())[0] == 401


def test_signing_out(app: App) -> None:
    """the old cookie is dead, not just forgotten by the browser."""
    status, _, headers = app.raw("POST", "/api/signout", app.owner("POST"), "{}")
    assert status == 200 and "Max-Age=0" in headers["Set-Cookie"]
    assert app.raw("GET", "/api/home", app.owner())[0] == 401


def test_logins_are_separate(app: App) -> None:
    """one person's code or session is no good for another."""
    app.stop()
    app.env["ALLOWED_LOGINS"] = f"{LOGIN},mom@example.com"
    app.start()
    mom = {**app.owner("POST"), "Tailscale-User-Login": "mom@example.com"}
    status, text, _ = app.raw("GET", "/api/home", mom)
    assert (status, loads(text)["enrolled"]) == (401, False)
    assert app.raw("POST", "/api/signin", mom, f'{{"code":"{code(app.secret)}"}}')[0] == 409
    app.enroll("mom@example.com")
    first = code(app.secret, 1)
    app.enroll()
    assert app.raw("POST", "/api/signin", app.owner("POST"), f'{{"code":"{first}"}}')[0] == 400
    assert app.raw("POST", "/api/signin", mom, f'{{"code":"{first}"}}')[0] == 200


def test_nothing_on_disk_is_readable(app: App) -> None:
    """no purchase, login or file header can be read without the key."""
    app.plaid.add("visabank", added=[tx("t", "visa", 1234.56, 0, "Zanzibar Teahouse", "FOOD_AND_DRINK_COFFEE")])
    app.connect("visabank", ["3333"])
    app.stop()
    files = [file for file in app.folder.iterdir() if file.stat().st_size]
    assert any(file.name.endswith("-wal") for file in files)
    for file in files:
        data = file.read_bytes().lower()
        for readable in [b"zanzibar", b"123456", LOGIN.encode(), b"visabank", b"create table"]:
            assert readable not in data, (file.name, readable)
    assert not (app.folder / "sprout-production.db").read_bytes().startswith(b"SQLite format 3")
    app.start()


def test_plaintext_database_is_refused(tmp_path: Path) -> None:
    """an unencrypted file is never opened, let alone added to."""
    from sqlite3 import connect
    old = connect(tmp_path / "sprout-production.db")
    old.execute("CREATE TABLE t (a)")
    old.commit()
    old.close()
    before = (tmp_path / "sprout-production.db").read_bytes()
    assert "SPROUT_KEY" in refused_start(tmp_path, {})
    assert (tmp_path / "sprout-production.db").read_bytes() == before


def test_data_from_the_old_name_still_opens(app: App) -> None:
    """an install from when this was called stash keeps its key, file and history."""
    app.connect("checkingbank", ["1111", "2222"])
    app.stop()
    for file in app.folder.glob("sprout-production.db*"):
        file.rename(file.with_name(file.name.replace("sprout", "stash")))
    app.env["STASH_KEY"] = app.env.pop("SPROUT_KEY")
    app.start()
    assert [bank["id"] for bank in app.get("/api/accounts")["banks"]] == ["checkingbank"]
    assert not (app.folder / "sprout-production.db").exists()


def test_sessions_from_before_email_sign_in_end(app: App) -> None:
    """an older database gains what it lacks, and its data stays."""
    app.connect("visabank", ["3333"])
    app.stop()
    app.sql("DROP TABLE sessions; CREATE TABLE sessions (id TEXT PRIMARY KEY, login TEXT NOT NULL,"
            " created_at INTEGER NOT NULL, used_at INTEGER NOT NULL)")
    app.start()
    assert app.raw("GET", "/api/home", app.owner())[0] == 401
    app.sign_in(code(app.secret, 1))
    assert [bank["id"] for bank in app.get("/api/accounts")["banks"]] == ["visabank"]


def test_plaid_script_is_contained(app: App) -> None:
    """the page with plaid's script may only call the linking addresses."""
    pages = {path: app.raw("GET", path, app.owner())[2] for path in ["/", "/connect", "/app.js", "/api/home", "/api/nope"]}
    link = pages["/connect"]
    rules = dict(rule.strip().split(" ", 1) for rule in link["Content-Security-Policy"].split(";"))
    ours = [source for source in rules["connect-src"].split() if "plaid.com" not in source]
    assert ours == [f"https://{HOST}/api/link/"]
    assert rules["frame-ancestors"] == "'none'" and rules["default-src"] == "'none'"
    assert "Cross-Origin-Opener-Policy" not in link
    for path, headers in pages.items():
        assert headers["Cross-Origin-Resource-Policy"] == "same-origin"
        if path != "/connect":
            assert headers["Cross-Origin-Opener-Policy"] == "same-origin"
            assert "plaid" not in headers["Content-Security-Policy"]
    # errors from before the address is even looked at would otherwise be a way around all this
    for path, extra, expected in [("/", {"Transfer-Encoding": "chunked"}, 411), ("/" + "a" * 900_000, {}, 431)]:
        status, _, headers = app.raw("GET", path, {**app.owner(), **extra})
        assert (status, headers["Cross-Origin-Opener-Policy"]) == (expected, "same-origin")
        assert "default-src 'none'" in headers["Content-Security-Policy"]


def test_demo_is_made_up_and_separate(app: App) -> None:
    """the demo signs in with its fixed code, shows data, and can't touch the real database."""
    app.stop()
    real = app.folder / "sprout-production.db"
    before = real.read_bytes()
    demo = app.env | {"DEMO": "on", "PUBLIC_URL": "http://localhost:3000"}
    # the real settings aren't needed, and aren't used when they're there
    for name in ["ALLOWED_LOGINS", "PLAID_CLIENT_ID", "PLAID_SECRET"]:
        del demo[name]
    app.env, normal, cookie = demo, app.env, app.cookie
    app.start()
    app.host, app.cookie = "localhost:3000", cookie
    status, text, _ = app.raw("GET", "/api/home", app.owner())
    assert (status, loads(text)["code"], loads(text)["login"]) == (401, "000000", "demo")
    app.post("/api/signin", {"code": "123456"}, 400)
    app.sign_in("000000")
    assert "made-up" in app.raw("GET", "/", app.owner())[1]
    home = app.get("/api/home")
    assert sorted(bank["status"] for bank in home["banks"]) == ["needs_login", "ok", "ok"]
    assert home["spent"] > 0 and home["net_worth"] > 0 and home["net_worth_before"]
    assert {item["type"] for item in home["review"]} >= {"transfer"}
    [matched] = app.sql("SELECT COUNT(*) FROM transfers WHERE status = 'matched'")
    assert matched[0] >= 8
    count = app.sql("SELECT COUNT(*) FROM transactions")
    app.post("/api/sync", {})
    assert app.sql("SELECT COUNT(*) FROM transactions") == count
    assert app.sql("SELECT COUNT(*) FROM transactions WHERE pending") == [(1,)]
    assert "Demo mode" in app.post("/api/link/token", {"bank": ""}, 400)["error"]
    app.post("/api/disconnect", {"bank": "demo-main"})
    assert "plaid.com" not in app.raw("GET", "/connect", app.owner())[2]["Content-Security-Policy"]
    # a real authenticator can replace the fixed code
    app.enroll("demo")
    app.post("/api/signin", {"code": "000000"}, 400)
    app.sign_in()
    assert app.plaid.requests == []
    app.stop()
    assert real.read_bytes() == before
    app.env, app.host = normal, HOST
    app.start()
    app.post("/api/signin", {"code": "000000"}, 400)
    assert app.raw("GET", "/api/home", {**app.owner(), "Tailscale-User-Login": "demo"})[0] == 403


def test_demo_settings_are_strict(tmp_path: Path) -> None:
    """a typo can't turn the demo on or off, and the real app never runs on plain http."""
    assert "DEMO" in refused_start(tmp_path, {"DEMO": "yes"})
    assert "PUBLIC_URL" in refused_start(tmp_path, {"PUBLIC_URL": "http://localhost:3000"})
    assert "PUBLIC_URL" in refused_start(tmp_path, {"DEMO": "on", "PUBLIC_URL": "http://sprout.example"})
    assert list(tmp_path.iterdir()) == []


def test_commands_need_good_words(tmp_path: Path) -> None:
    """a mistyped command explains itself instead of starting a second server."""
    env = App.settings(tmp_path)
    done = run([str(BINARY), "enrol", LOGIN], env=env, stdout=PIPE, stderr=STDOUT, text=True, timeout=5)
    assert done.returncode == 1 and "sprout enroll" in done.stdout
