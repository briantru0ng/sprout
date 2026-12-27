"""a stand-in for ollama that can also misbehave."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from collections.abc import Callable
from threading import Thread
from json import dumps, loads
from typing import Any

Reply = Callable[[dict[str, Any], str], Any]


class FakeOllama:
    """answers each kind of request with a function that tests can swap."""

    def __init__(self) -> None:
        self.requests: list[dict[str, Any]] = []
        self.known: dict[str, str] = {}
        self.status = 200
        self.installed = ["test-model", "other:latest", "far:cloud"]
        self.replies: dict[str, Reply] = {"answers": self.sort, "headline": self.summarize, "kind": self.search}
        self.search_result: Any = {}

    def sort(self, _: dict[str, Any], text: str) -> Any:
        """files merchants it knows and is unsure about the rest."""
        return {"answers": [{"id": m["id"], "category": self.known.get(m["merchant"], "unsure")} for m in loads(text)]}

    def summarize(self, _: dict[str, Any], text: str) -> Any:
        """picks the last fact, so a test can tell the picks were used."""
        return {"headline": "You had an ordinary month.", "picks": [loads(text)[-1]["id"]]}

    def search(self, _: dict[str, Any], __: str) -> Any:
        """returns whatever search the test prepared."""
        return self.search_result

    def asked(self, field: str) -> list[dict[str, Any]]:
        """requests of one kind."""
        return [r for r in self.requests if field in r["format"]["properties"]]

    def start(self, port: int = 0) -> str:
        """serves on a local port, a free one unless named, and returns its address."""
        fake = self

        class Handler(BaseHTTPRequestHandler):
            """answers /api/chat and /api/tags, and stays quiet."""

            def do_GET(self) -> None:
                """lists the installed models."""
                data = dumps({"models": [{"name": name} for name in fake.installed]}).encode()
                self.send_response(200 if self.path == "/api/tags" else 404)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def do_POST(self) -> None:
                """reads a chat request, answers with json inside the message."""
                body = loads(self.rfile.read(int(self.headers["Content-Length"])))
                fake.requests.append(body)
                kind = next(name for name in fake.replies if name in body["format"]["properties"])
                reply = fake.replies[kind](body, body["messages"][-1]["content"])
                content = reply if isinstance(reply, str) else dumps(reply)
                answer = {"message": {"role": "assistant", "content": content}, "done": True}
                data = dumps(answer if fake.status == 200 else {"error": "model not found"}).encode()
                self.send_response(fake.status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *_: Any) -> None:
                """no request log."""

        server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        Thread(target=server.serve_forever, daemon=True).start()
        return f"http://127.0.0.1:{server.server_port}"
