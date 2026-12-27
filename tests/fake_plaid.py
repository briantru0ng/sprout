"""a stand-in for plaid's api, so the whole app can be tested without a real bank."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from datetime import date, timedelta
from threading import Thread
from json import dumps, loads
from typing import Any

TODAY = date.today()


def tx(key: str, account: str, amount: float, days_ago: int, name: str, category: str, **extra: Any) -> dict[str, Any]:
    """one transaction the way plaid sends it. positive amounts are money out."""
    day = (TODAY - timedelta(days=days_ago)).isoformat()
    return {
        "transaction_id": key, "account_id": account, "amount": amount, "date": day,
        "authorized_date": None, "name": name.upper(), "merchant_name": name,
        "merchant_entity_id": None, "pending": False, "pending_transaction_id": None,
        "iso_currency_code": "USD", "unofficial_currency_code": None,
        "personal_finance_category": {"primary": "X", "detailed": category}, **extra,
    }


def account(key: str, name: str, mask: str, kind: str, subtype: str, balance: float) -> dict[str, Any]:
    """one account the way plaid sends it."""
    return {
        "account_id": key, "name": name, "mask": mask, "type": kind, "subtype": subtype,
        "balances": {"current": balance, "available": None, "iso_currency_code": "USD"},
    }


class FakePlaid:
    """holds the fake banks. each item is a list of pages, and a cursor is a page number."""

    def __init__(self) -> None:
        self.accounts: dict[str, list[dict[str, Any]]] = {}
        self.pages: dict[str, list[dict[str, Any]]] = {}
        self.errors: dict[str, str] = {}
        self.requests: list[tuple[str, dict[str, Any]]] = []
        self.shift_once = False
        self.ready = True
        # each plaid account that exists, and which one linked each bank
        self.keys = {"test-client": "test-secret"}
        self.linked: dict[str, str] = {}

    def add(self, item: str, *, added: list[Any] = [], modified: list[Any] = [], removed: list[str] = []) -> None:
        """queues one page of changes."""
        gone = [{"transaction_id": key, "account_id": "x"} for key in removed]
        self.pages.setdefault(item, []).append({"added": added, "modified": modified, "removed": gone})

    def answer(self, path: str, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """what plaid would say."""
        self.requests.append((path, body))
        client = str(body.get("client_id"))
        if client not in self.keys or self.keys[client] != body.get("secret"):
            return 400, {"error_code": "INVALID_API_KEYS", "error_message": "bad keys"}
        if path == "/link/token/create":
            return 200, {"link_token": f"link-{len(self.requests)}"}
        if path == "/item/public_token/exchange":
            item = body["public_token"].removeprefix("public-")
            self.linked[item] = client
            return 200, {"item_id": item, "access_token": f"access-{item}"}
        item = body["access_token"].removeprefix("access-")
        # a token works only with the account that made it
        if self.linked.get(item, client) != client:
            return 400, {"error_code": "INVALID_ACCESS_TOKEN", "error_message": "wrong plaid account"}
        if item in self.errors:
            return 400, {"error_code": self.errors[item], "error_message": "the bank said no"}
        if path in ("/accounts/get", "/accounts/balance/get"):
            return 200, {"accounts": self.accounts[item]}
        if path == "/item/remove":
            return 200, {"request_id": "x"}
        if not self.ready:
            return 200, {"added": [], "modified": [], "removed": [], "has_more": False, "next_cursor": "",
                         "transactions_update_status": "NOT_READY"}
        at, pages = int(body.get("cursor", 0)), self.pages.get(item, [])
        if at == 1 and self.shift_once:
            self.shift_once = False
            return 400, {"error_code": "TRANSACTIONS_SYNC_MUTATION_DURING_PAGINATION", "error_message": "shifted"}
        page = pages[at] if at < len(pages) else {"added": [], "modified": [], "removed": []}
        after = min(at + 1, len(pages))
        return 200, {**page, "next_cursor": str(after), "has_more": after < len(pages),
                     "transactions_update_status": "HISTORICAL_UPDATE_COMPLETE"}

    def start(self) -> str:
        """serves on a free local port and returns its address."""
        plaid = self

        class Handler(BaseHTTPRequestHandler):
            """answers posts and stays quiet."""

            def do_POST(self) -> None:
                """reads json, answers json."""
                body = loads(self.rfile.read(int(self.headers["Content-Length"])))
                status, answer = plaid.answer(self.path, body)
                data = dumps(answer).encode()
                self.send_response(status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *_: Any) -> None:
                """no request log."""

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        Thread(target=server.serve_forever, daemon=True).start()
        return f"http://127.0.0.1:{server.server_port}"
