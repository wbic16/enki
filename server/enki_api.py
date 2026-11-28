#!/usr/bin/env python3
"""Enki per-user dataset backend (task 36.8.7/9.7.15/8.7.11).

Single-file Python 3 stdlib-only service. Enki's dataset is unique to each
logged-in user; identity comes from the phext.tech SSO broker via a sealed
assertion, verified here exactly the way the broker mints it.

Flow (modeled on the Wishnode SSO consumer):
  1. The browser returns from phext.tech to
     GET /api/auth/callback?assertion=<token>.
  2. The assertion is a JSON body sealed with HMAC-SHA256 under
     PHEXT_SSO_SECRET (wire format: base64url(body) "." base64url(hmac)).
     We verify the seal in constant time, require aud == PHEXT_SSO_AUDIENCE,
     a lifetime of at most 120 s, an iat no more than 30 s in the future,
     and a single-use jti (in-memory replay cache). The identity claim is
     `who` (the broker's SsoAssertionBody serializes `who`).
  3. On success we mint our own session cookie `phext_session`: the session
     JSON sealed with HMAC-SHA256 under PHEXT_SESSION_SECRET, carrying
     who / handle / name / csrf / exp.
  4. GET /api/session validates the cookie locally (own secret, exp,
     non-empty csrf and who) — no broker round-trip.
  5. GET/PUT /api/dataset read and replace the caller's dataset. Datasets
     are keyed by `who` ONLY (never handle), one file per user under
     ENKI_DATA_DIR named sha256(who).hexdigest() + ".json", written
     atomically (tmp + rename). A user with no dataset yet starts from the
     blank slate. PUT additionally requires the x-csrf-token header to
     match the session csrf.

Binds 127.0.0.1 on ENKI_PORT (default 8951). Structured JSON-lines logging
to stderr; secrets, tokens and cookies are never logged.
"""

import base64
import hashlib
import hmac
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

# --------------------------------------------------------------------------
# Configuration (environment)
# --------------------------------------------------------------------------

SSO_SECRET = os.environ.get("PHEXT_SSO_SECRET", "")
SESSION_SECRET = os.environ.get("PHEXT_SESSION_SECRET", "")
SSO_AUDIENCE = os.environ.get("PHEXT_SSO_AUDIENCE", "enki")
SSO_PROVIDER_URL = os.environ.get(
    "PHEXT_SSO_PROVIDER_URL", "https://phext.tech").rstrip("/")
COOKIE_SECURE = os.environ.get("PHEXT_COOKIE_SECURE", "0") == "1"
PORT = int(os.environ.get("ENKI_PORT", "8951"))
DATA_DIR = os.environ.get("ENKI_DATA_DIR", "data")

SESSION_COOKIE = "phext_session"
SESSION_TTL = 1209600  # 14 days, seconds; also the cookie Max-Age
ASSERTION_MAX_LIFETIME = 120  # seconds
ASSERTION_IAT_SKEW = 30  # seconds
MAX_DATASET_BYTES = 5 * 1024 * 1024

BLANK_DATASET = {
    "cards": [],
    "links": [],
    "pos": {},
    "feed": [],
    "nextId": 1,
    "addsSinceRate": 0,
    "ratings": {},
    "ref": None,
}


def log(event, **fields):
    """One structured JSON line to stderr. Never pass secrets here."""
    record = {"ts": int(time.time()), "event": event}
    record.update(fields)
    sys.stderr.write(json.dumps(record, separators=(",", ":")) + "\n")
    sys.stderr.flush()


# --------------------------------------------------------------------------
# Sealed tokens: base64url(json) "." base64url(HMAC-SHA256(secret, body))
# --------------------------------------------------------------------------

def _b64url_encode(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def _b64url_decode(text):
    pad = "=" * (-len(text) % 4)
    return base64.urlsafe_b64decode(text + pad)


def seal(secret, payload):
    body = _b64url_encode(
        json.dumps(payload, separators=(",", ":"), sort_keys=True).encode())
    sig = hmac.new(secret.encode(), body.encode(), hashlib.sha256).digest()
    return body + "." + _b64url_encode(sig)


def open_sealed(secret, token):
    """Return the payload dict, or None if the seal does not verify."""
    if not token or "." not in token:
        return None
    body, _, sig = token.partition(".")
    expected = hmac.new(
        secret.encode(), body.encode(), hashlib.sha256).digest()
    try:
        given = _b64url_decode(sig)
        raw = _b64url_decode(body)
    except Exception:
        return None
    if not hmac.compare_digest(expected, given):
        return None
    try:
        payload = json.loads(raw.decode())
    except Exception:
        return None
    return payload if isinstance(payload, dict) else None


# --------------------------------------------------------------------------
# Assertion verification (broker -> us)
# --------------------------------------------------------------------------

_jti_lock = threading.Lock()
_jti_seen = {}  # jti -> exp (unix seconds)


def _prune_jti(now):
    stale = [j for j, exp in _jti_seen.items() if exp < now]
    for j in stale:
        del _jti_seen[j]


def verify_assertion(token):
    """Return the assertion payload, or None if it must be rejected."""
    payload = open_sealed(SSO_SECRET, token)
    if payload is None:
        return None
    now = int(time.time())
    if payload.get("aud") != SSO_AUDIENCE:
        return None
    iat = payload.get("iat")
    exp = payload.get("exp")
    if not isinstance(iat, int) or not isinstance(exp, int):
        return None
    if exp - iat > ASSERTION_MAX_LIFETIME:
        return None
    if now > exp:
        return None  # expired
    if iat > now + ASSERTION_IAT_SKEW:
        return None  # minted too far in the future
    if not payload.get("who"):
        return None
    jti = payload.get("jti")
    if not jti:
        return None
    with _jti_lock:
        _prune_jti(now)
        if jti in _jti_seen:
            return None  # replay
        _jti_seen[jti] = exp
    return payload


# --------------------------------------------------------------------------
# Sessions (us -> browser cookie)
# --------------------------------------------------------------------------

def session_cookie_header(value, max_age):
    parts = [
        "%s=%s" % (SESSION_COOKIE, value),
        "HttpOnly",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=%d" % max_age,
    ]
    if COOKIE_SECURE:
        parts.append("Secure")
    return "; ".join(parts)


def read_session(handler):
    """Validate the session cookie locally. Return session dict or None."""
    header = handler.headers.get("Cookie") or ""
    token = None
    for part in header.split(";"):
        name, _, value = part.strip().partition("=")
        if name == SESSION_COOKIE:
            token = value
            break
    if not token:
        return None
    session = open_sealed(SESSION_SECRET, token)
    if session is None:
        return None
    if int(time.time()) > int(session.get("exp") or 0):
        return None
    if not session.get("csrf") or not session.get("who"):
        return None
    return session


# --------------------------------------------------------------------------
# Dataset storage: one file per user, keyed by sha256(who)
# --------------------------------------------------------------------------

def dataset_path(who):
    name = hashlib.sha256(who.encode()).hexdigest() + ".json"
    return os.path.join(DATA_DIR, name)


def load_dataset(who):
    path = dataset_path(who)
    try:
        with open(path, "rb") as fh:
            data = json.loads(fh.read().decode())
        if isinstance(data, dict):
            return data
    except (OSError, ValueError):
        pass
    return None


def store_dataset(who, data):
    os.makedirs(DATA_DIR, exist_ok=True)
    path = dataset_path(who)
    tmp = "%s.tmp-%d" % (path, os.getpid())
    with open(tmp, "wb") as fh:
        fh.write(json.dumps(data, separators=(",", ":")).encode())
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp, path)


# --------------------------------------------------------------------------
# HTTP handler
# --------------------------------------------------------------------------

class EnkiHandler(BaseHTTPRequestHandler):
    server_version = "EnkiAPI/1.0"
    protocol_version = "HTTP/1.1"

    # -- plumbing ----------------------------------------------------------
    def log_message(self, fmt, *args):  # silence default access log
        pass

    def _send_json(self, status, obj):
        body = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        log("response", method=self.command, path=self.path, status=status)

    def _send_redirect(self, location, cookie_header=None):
        self.send_response(302)
        self.send_header("Location", location)
        if cookie_header is not None:
            self.send_header("Set-Cookie", cookie_header)
        self.send_header("Content-Length", "0")
        self.end_headers()
        log("response", method=self.command, path=self.path, status=302)

    def _not_found(self):
        self._send_json(404, {"error": "not found"})

    # -- routes ------------------------------------------------------------
    def do_GET(self):
        parsed = urlparse(self.path)
        route = parsed.path
        if route == "/api/auth/callback":
            self._handle_callback(parsed)
        elif route == "/api/session":
            self._handle_session()
        elif route == "/api/auth/logout":
            self._send_redirect(
                "/", session_cookie_header("", 0))
        elif route == "/api/dataset":
            self._handle_dataset_get()
        else:
            self._not_found()

    def do_PUT(self):
        parsed = urlparse(self.path)
        if parsed.path == "/api/dataset":
            self._handle_dataset_put()
        else:
            self._not_found()

    def do_POST(self):
        self._not_found()

    def do_DELETE(self):
        self._not_found()

    def do_PATCH(self):
        self._not_found()

    # -- handlers ----------------------------------------------------------
    def _handle_callback(self, parsed):
        params = parse_qs(parsed.query)
        token = (params.get("assertion") or [""])[0]
        payload = verify_assertion(token)
        if payload is None:
            log("assertion_rejected")
            self._send_json(403, {"error": "invalid assertion"})
            return
        now = int(time.time())
        session = {
            "who": payload.get("who"),
            "handle": payload.get("handle"),
            "name": payload.get("name"),
            "csrf": payload.get("csrf"),
            "exp": now + SESSION_TTL,
        }
        cookie = session_cookie_header(
            seal(SESSION_SECRET, session), SESSION_TTL)
        ret = payload.get("ret") or "/"
        if not isinstance(ret, str) or not ret.startswith("/") \
                or ret.startswith("//"):
            ret = "/"
        log("sign_in", who=session["who"])
        self._send_redirect(ret, cookie)

    def _handle_session(self):
        session = read_session(self)
        if session is None:
            self._send_json(200, {
                "signed_in": False,
                "sso": "%s/api/auth/sso/%s" % (SSO_PROVIDER_URL, SSO_AUDIENCE),
                "providers": [],
            })
            return
        self._send_json(200, {
            "signed_in": True,
            "who": session.get("who"),
            "handle": session.get("handle"),
            "name": session.get("name"),
            "csrf": session.get("csrf"),
        })

    def _handle_dataset_get(self):
        session = read_session(self)
        if session is None:
            self._send_json(401, {"error": "signed out"})
            return
        data = load_dataset(session["who"])
        if data is None:
            data = json.loads(json.dumps(BLANK_DATASET))  # deep copy
            store_dataset(session["who"], data)
            log("dataset_created", who=session["who"])
        self._send_json(200, data)

    def _handle_dataset_put(self):
        session = read_session(self)
        if session is None:
            self._send_json(401, {"error": "signed out"})
            return
        csrf = self.headers.get("x-csrf-token") or ""
        if not csrf or not hmac.compare_digest(csrf, session["csrf"]):
            log("csrf_rejected", who=session["who"])
            self._send_json(403, {"error": "bad csrf token"})
            return
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        if length > MAX_DATASET_BYTES:
            self._send_json(413, {"error": "dataset too large"})
            return
        raw = self.rfile.read(length) if length else b""
        try:
            data = json.loads(raw.decode())
        except Exception:
            self._send_json(400, {"error": "invalid json"})
            return
        if not isinstance(data, dict) or not isinstance(
                data.get("cards"), list):
            self._send_json(400, {"error": "dataset must be an object "
                                           "with a cards array"})
            return
        store_dataset(session["who"], data)
        log("dataset_saved", who=session["who"], bytes=len(raw))
        self._send_json(200, {"ok": True})


def main():
    if not SSO_SECRET or not SESSION_SECRET:
        sys.stderr.write(
            "enki_api: PHEXT_SSO_SECRET and PHEXT_SESSION_SECRET "
            "must be set\n")
        return 1
    os.makedirs(DATA_DIR, exist_ok=True)
    server = ThreadingHTTPServer(("127.0.0.1", PORT), EnkiHandler)
    log("listening", port=PORT, data_dir=DATA_DIR)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
