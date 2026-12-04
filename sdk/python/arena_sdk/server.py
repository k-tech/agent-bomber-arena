"""Minimal HTTP server for Agent Bomber Arena agents (standard library only).

Usage:

    from arena_sdk import run

    def decide(observation, request):
        return {"action": "STAY"}

    run(decide, port=9001)

The server exposes:
  POST /agent/decide   -> calls decide(observation, request) and returns its JSON
  GET  /agent/health   -> {"ok": true}

If a secret is configured (argument or ARENA_AGENT_SECRET env var), every request's
X-Arena-Signature header is verified: sha256=HMAC_SHA256(secret, f"{timestamp}.{body}").
"""

from __future__ import annotations

import hashlib
import hmac
import json
import logging
import os
import threading
import time
import traceback
from collections import OrderedDict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable, Dict, Optional, Union

PROTOCOL_VERSION = "1.0"
ACTIONS = {"UP", "DOWN", "LEFT", "RIGHT", "STAY", "BOMB", "WAIT", "SURRENDER"}
MAX_BODY = 1024 * 1024
MAX_CLOCK_SKEW_MS = 5 * 60 * 1000

log = logging.getLogger("arena_sdk")

DecideFn = Callable[[Dict[str, Any], Dict[str, Any]], Union[Dict[str, Any], str]]


def verify_signature(secret: str, timestamp: str, body: bytes, signature: str) -> bool:
    mac = hmac.new(secret.encode(), timestamp.encode() + b"." + body, hashlib.sha256).hexdigest()
    return hmac.compare_digest("sha256=" + mac, signature or "")


def normalize(result: Union[Dict[str, Any], str, None]) -> Dict[str, Any]:
    """Accepts a bare action string or a response dict; always returns a valid response."""
    if isinstance(result, str):
        result = {"action": result}
    if not isinstance(result, dict) or not isinstance(result.get("action"), str):
        return {"action": "STAY", "reasoning": "sdk: decide() returned no action"}
    out = dict(result)
    out["action"] = out["action"].strip().upper()
    if out["action"] not in ACTIONS:
        log.warning("decide() returned unknown action %r", out["action"])
    if "reasoning" in out and out["reasoning"] is not None:
        out["reasoning"] = str(out["reasoning"])[:500]
    return out


class _Handler(BaseHTTPRequestHandler):
    server_version = "arena-sdk-python/1.0"
    decide: DecideFn
    secret: Optional[str]
    cache: "OrderedDict[str, bytes]"
    cache_lock: threading.Lock

    def log_message(self, fmt, *args):  # quieter default logging
        log.debug("%s - %s", self.address_string(), fmt % args)

    def _send(self, code: int, payload: Dict[str, Any] | bytes) -> None:
        body = payload if isinstance(payload, bytes) else json.dumps(payload).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.rstrip("/") in ("/agent/health", "/health"):
            self._send(200, {"ok": True, "protocol_version": PROTOCOL_VERSION})
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self):
        if self.path.split("?")[0].rstrip("/") not in ("/agent/decide", ""):
            self._send(404, {"error": "not found"})
            return
        length = int(self.headers.get("Content-Length") or 0)
        if length <= 0 or length > MAX_BODY:
            self._send(413, {"error": "bad content length"})
            return
        body = self.rfile.read(length)
        if self.secret:
            ts = self.headers.get("X-Arena-Timestamp", "")
            sig = self.headers.get("X-Arena-Signature", "")
            try:
                skew = abs(int(time.time() * 1000) - int(ts))
            except ValueError:
                skew = MAX_CLOCK_SKEW_MS + 1
            if skew > MAX_CLOCK_SKEW_MS or not verify_signature(self.secret, ts, body, sig):
                self._send(401, {"error": "bad signature"})
                return
        try:
            request = json.loads(body)
        except json.JSONDecodeError:
            self._send(400, {"error": "invalid json"})
            return
        rid = request.get("request_id")
        if rid:
            with self.cache_lock:
                cached = self.cache.get(rid)
            if cached is not None:  # idempotent retries
                self._send(200, cached)
                return
        try:
            result = normalize(type(self).decide(request.get("observation", {}), request))
        except Exception as exc:  # never crash the agent server
            log.error("decide() raised: %s\n%s", exc, traceback.format_exc())
            result = {"action": "STAY", "reasoning": f"sdk: decide() raised {type(exc).__name__}"}
        payload = json.dumps(result).encode()
        if rid:
            with self.cache_lock:
                self.cache[rid] = payload
                while len(self.cache) > 512:
                    self.cache.popitem(last=False)
        self._send(200, payload)


def make_server(decide: DecideFn, host: str = "0.0.0.0", port: int = 9001, secret: Optional[str] = None) -> ThreadingHTTPServer:
    secret = secret if secret is not None else os.environ.get("ARENA_AGENT_SECRET") or None
    handler = type(
        "AgentHandler",
        (_Handler,),
        {"decide": staticmethod(decide), "secret": secret, "cache": OrderedDict(), "cache_lock": threading.Lock()},
    )
    return ThreadingHTTPServer((host, port), handler)


def run(decide: DecideFn, host: str = "0.0.0.0", port: Optional[int] = None, secret: Optional[str] = None) -> None:
    """Serve `decide` forever. Port defaults to $PORT or 9001."""
    logging.basicConfig(level=os.environ.get("ARENA_LOG_LEVEL", "INFO"), format="%(asctime)s %(levelname)s %(message)s")
    port = port or int(os.environ.get("PORT", "9001"))
    srv = make_server(decide, host, port, secret)
    log.info("agent listening on http://%s:%d/agent/decide (signature check: %s)", host, port, "on" if srv.RequestHandlerClass.secret else "off")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()
