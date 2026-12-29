"""Loopback HTTP/1.1 test server for R SDK tests, with a control endpoint for R."""

from __future__ import annotations

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import gzip
import importlib.util
import json
import os
from pathlib import Path
import socket
import sys
import threading
import time
from typing import Any

# Reuse the Python SDK's conformance replies so both SDKs exercise identical fixtures.
REPO_ROOT = Path(os.environ.get("HGVS_REPO_ROOT") or Path(__file__).resolve().parents[3])
_PY_SERVER_PATH = REPO_ROOT / "sdk/python/tests/server.py"
_SPEC = importlib.util.spec_from_file_location("_hgvs_py_test_server", _PY_SERVER_PATH)
assert _SPEC is not None and _SPEC.loader is not None
_PY_SERVER = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = _PY_SERVER
_SPEC.loader.exec_module(_PY_SERVER)

SAMPLE_INFO = _PY_SERVER.SAMPLE_INFO
SAMPLE_NORMALIZE_3PRIME = _PY_SERVER.SAMPLE_NORMALIZE_3PRIME
SAMPLE_NORMALIZE_5PRIME = _PY_SERVER.SAMPLE_NORMALIZE_5PRIME
RecordedCall = _PY_SERVER.RecordedCall
ScriptedReply = _PY_SERVER.ScriptedReply
conformance_handler = _PY_SERVER.conformance_handler
load_conformance = _PY_SERVER.load_conformance


class _ReusableThreadingServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True


class RTestLoopbackServer:
    """Loopback server exposing conformance routes plus /_control/* for R tests."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.calls: list[RecordedCall] = []
        self.file_handler = None
        self._queue: list[ScriptedReply] = []
        self._slow_started = threading.Event()
        self._slow_release = threading.Event()
        self._stalls: list[threading.Event] = []
        self._server = _ReusableThreadingServer(("127.0.0.1", 0), self._make_handler())
        host, port = self._server.server_address[:2]
        self.url = f"http://{host}:{port}"
        self._thread = threading.Thread(
            target=self._server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True
        )

    def reset_slow(self) -> None:
        self._slow_started.clear()
        self._slow_release.clear()

    def wait_slow_started(self, timeout: float = 10.0) -> bool:
        return self._slow_started.wait(timeout=timeout)

    def release_slow(self) -> None:
        self._slow_release.set()

    def _handle_control(self, method: str, path: str, body: bytes) -> ScriptedReply:
        if path.startswith("/_control/files/"):
            name, _, transcripts = path.removeprefix("/_control/files/").partition("?")
            if name == "count":
                return ScriptedReply(200, str(len(self.calls)) + "\n")
            if name == "table":
                self.file_handler = _PY_SERVER.table_server()
            elif name == "choices":
                questions = load_conformance("files/questions.json")
                self.file_handler = _PY_SERVER.table_server(questions["tableChoices"])
            elif name == "noGnomad":
                q = load_conformance("files/questions.json")[name]
                self.file_handler = lambda call: ScriptedReply(q["status"], q["reply"])
            elif name == "damaged":
                self.file_handler = _PY_SERVER.replies(_PY_SERVER.FILES / "states.json", damaged=True)
            elif name == "outage":
                q = load_conformance("files/questions.json")["outage"]
                answer = _PY_SERVER.replies(_PY_SERVER.FILES / q["file"].replace(".vcf", ".json"))

                def down(call):
                    if call.path == "/annotate" and q["request"] in call.json_body["variants"][0]:
                        return ScriptedReply(q["status"], q["reply"])
                    return answer(call)
                self.file_handler = down
            else:
                self.file_handler = _PY_SERVER.replies(_PY_SERVER.FILES / name, transcripts or None)
            self.calls.clear()
            return ScriptedReply(200, "ready\n")

        if method == "POST" and path == "/_control/reset":
            self.file_handler = None
            with self._lock:
                self.calls.clear()
                self._queue.clear()
                for ev in self._stalls:
                    ev.set()
                self._stalls.clear()
            return ScriptedReply(200, {"ok": True})

        if method == "GET" and path == "/_control/dead_url":
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
                s.bind(("127.0.0.1", 0))
                dead_port = s.getsockname()[1]
            return ScriptedReply(200, {"url": f"http://127.0.0.1:{dead_port}"})

        if method == "GET" and path == "/_control/calls":
            with self._lock:
                serialized = [
                    {
                        "method": c.method,
                        "path": c.path,
                        "headers": c.headers,
                        "body": c.body.decode("utf-8", errors="replace"),
                        "client_port": c.client_port,
                    }
                    for c in self.calls
                ]
            return ScriptedReply(200, {"calls": serialized})

        if method == "POST" and path == "/_control/enqueue":
            spec = json.loads(body.decode("utf-8"))
            items = spec if isinstance(spec, list) else [spec]
            with self._lock:
                for item in items:
                    delay_ms = int(item.get("delay_ms", 0))
                    raw_http = item.get("raw_http")
                    on_req = None
                    if item.get("stall"):
                        ev = threading.Event()
                        self._stalls.append(ev)
                        on_req = lambda _call, e=ev: e.wait(timeout=5.0)
                    elif delay_ms > 0:
                        def _sleep(_call: RecordedCall, ms: int = delay_ms) -> None:
                            time.sleep(ms / 1000.0)
                        on_req = _sleep
                    raw_body: Any = item.get("body", {})
                    pad_bytes = int(item.get("pad_bytes", 0))
                    if pad_bytes > 0 and isinstance(raw_body, str):
                        raw_body = raw_body + (" " * pad_bytes)
                    headers = dict(item.get("headers", {}))
                    if item.get("location_path"):
                        headers["Location"] = f"{self.url}{item['location_path']}"
                    if item.get("gzip"):
                        payload = raw_body.encode("utf-8") if isinstance(raw_body, str) else json.dumps(raw_body).encode("utf-8")
                        raw_body = gzip.compress(payload)
                        headers["Content-Encoding"] = "gzip"
                    self._queue.append(
                        ScriptedReply(
                            status=int(item.get("status", 200)),
                            body=raw_body,
                            headers=headers,
                            raw_http=raw_http.encode("utf-8") if isinstance(raw_http, str) else None,
                            on_request=on_req,
                            close_connection=bool(item.get("close_connection", False)),
                        )
                    )
            return ScriptedReply(200, {"queued": len(items)})

        return ScriptedReply(404, {"error": {"code": "not_found", "message": "Unknown control route"}})

    def _next_reply(self, call: RecordedCall) -> ScriptedReply:
        if call.path.startswith("/_control/"):
            return self._handle_control(call.method, call.path, call.body)

        with self._lock:
            self.calls.append(call)
            if self._queue:
                return self._queue.pop(0)

        if self.file_handler is not None:
            return self.file_handler(call)
        if call.method == "GET" and call.path.startswith("/gene/BRCA1"):
            reply = _PY_SERVER.recorded_gene(call.path.replace("/gene/BRCA1", "/gene/H3-3A", 1))
            body = json.loads(json.dumps(reply.body).replace("H3-3A", "BRCA1"))
            return ScriptedReply(reply.status, body)

        # Special variant trigger for real SIGINT interrupt testing:
        if call.method == "POST" and call.path == "/parse":
            payload = call.json_body
            if payload.get("variants", [None])[0] in ("slow", "fast"):
                time.sleep(0.15 if payload["variants"][0] == "slow" else 0.05)
            if payload.get("variant") == "__SLOW_INTERRUPT__" or (
                isinstance(payload.get("variants"), list)
                and "__SLOW_INTERRUPT__" in payload["variants"]
            ):
                def _stall(_call: RecordedCall) -> None:
                    self._slow_started.set()
                    self._slow_release.wait(timeout=15.0)

                genomic = load_conformance("parse/genomic.json")
                if "variants" in payload:
                    rows = [dict(genomic, input=v, hgvs=v) for v in payload["variants"]]
                    return ScriptedReply(200, {"results": rows}, on_request=_stall)
                res = dict(genomic, input=payload["variant"], hgvs=payload["variant"])
                return ScriptedReply(200, res, on_request=_stall)

        return conformance_handler(call)

    def _make_handler(self) -> type[BaseHTTPRequestHandler]:
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: object) -> None:  # noqa: A002
                return

            def do_GET(self) -> None:  # noqa: N802
                self._handle("GET")

            def do_POST(self) -> None:  # noqa: N802
                self._handle("POST")

            def _handle(self, method: str) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                body = self.rfile.read(length) if length > 0 else b""
                call = RecordedCall(
                    method=method,
                    path=self.path,
                    headers={k.lower(): v for k, v in self.headers.items()},
                    body=body,
                    client_port=self.client_address[1],
                )
                reply = outer._next_reply(call)
                if reply.on_request is not None:
                    reply.on_request(call)
                if reply.raw_http is not None:
                    try:
                        self.wfile.write(reply.raw_http)
                        self.wfile.flush()
                    except OSError:
                        pass
                    self.close_connection = True
                    return
                if isinstance(reply.body, bytes):
                    payload = reply.body
                elif isinstance(reply.body, str):
                    payload = reply.body.encode("utf-8")
                else:
                    payload = json.dumps(reply.body).encode("utf-8")
                self.send_response(reply.status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                if reply.close_connection:
                    self.send_header("Connection", "close")
                    self.close_connection = True
                for name, value in reply.headers.items():
                    self.send_header(name, value)
                self.end_headers()
                try:
                    self.wfile.write(payload)
                    self.wfile.flush()
                except OSError:
                    self.close_connection = True

        return Handler

    def __enter__(self) -> RTestLoopbackServer:
        self._thread.start()
        return self

    def __exit__(self, *_: object) -> None:
        self._slow_release.set()
        for ev in self._stalls:
            ev.set()
        self._server.shutdown()
        self._server.server_close()
        self._thread.join(timeout=5.0)
