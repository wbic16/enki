#!/usr/bin/env python3
"""End-to-end tests for enki_api.py (task 36.8.7/9.7.15/8.7.11).

Stdlib only. Boots the real server on a scratch port with test secrets,
mints SSO assertions exactly as the phext.tech broker does (an
SsoAssertionBody JSON — aud / who / handle / name / csrf / ret / iat / exp /
jti — sealed with HMAC-SHA256 under the shared secret, wire format
base64url(body) "." base64url(hmac)), and proves the consumer contract:

  * callback sets a session cookie
  * /api/session reports signed_in with the right who
  * first /api/dataset is the blank slate
  * PUT then GET round-trips
  * a second user (different who) gets a DIFFERENT blank dataset
  * PUT without csrf -> 403
  * forged / expired assertion -> rejected
  * logged-out /api/dataset -> 401

Run: python3 test_enki_api.py   (exit 0 = all checks passed)
"""

import base64
import hashlib
import hmac
import http.client
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
SERVER = os.path.join(HERE, "enki_api.py")

SSO_SECRET = "test-sso-secret"
SESSION_SECRET = "test-session-secret"
AUDIENCE = "enki"

BLANK = {"cards": [], "links": [], "pos": {}, "feed": [], "nextId": 1,
         "addsSinceRate": 0, "ratings": {}, "ref": None}

FAILURES = []


def check(name, condition, detail=""):
    status = "PASS" if condition else "FAIL"
    print("[%s] %s%s" % (status, name, (" — " + detail) if detail else ""))
    if not condition:
        FAILURES.append(name)


def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def seal(secret, payload):
    body = b64url(json.dumps(
        payload, separators=(",", ":"), sort_keys=True).encode())
    sig = hmac.new(secret.encode(), body.encode(), hashlib.sha256).digest()
    return body + "." + b64url(sig)


def mint_assertion(who, handle, name, csrf, secret=SSO_SECRET,
                   lifetime=60, iat_offset=0, aud=AUDIENCE):
    now = int(time.time()) + iat_offset
    return seal(secret, {
        "aud": aud,
        "who": who,
        "handle": handle,
        "name": name,
        "csrf": csrf,
        "ret": "/",
        "iat": now,
        "exp": now + lifetime,
        "jti": uuid.uuid4().hex,
    })


def free_port():
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    sock.close()
    return port


class Client:
    def __init__(self, port):
        self.port = port

    def req(self, method, path, headers=None, body=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        conn.request(method, path, body=body, headers=headers or {})
        resp = conn.getresponse()
        data = resp.read()
        out = (resp.status, dict(resp.getheaders()), data)
        conn.close()
        return out


def sign_in(client, who, handle, name, csrf):
    token = mint_assertion(who, handle, name, csrf)
    status, headers, _ = client.req(
        "GET", "/api/auth/callback?assertion=" + token)
    cookie = headers.get("Set-Cookie", "")
    session_pair = cookie.split(";")[0] if cookie else ""
    return status, headers, cookie, session_pair


def main():
    port = free_port()
    data_dir = tempfile.mkdtemp(prefix="enki-test-data-")
    env = dict(os.environ)
    env.update({
        "PHEXT_SSO_SECRET": SSO_SECRET,
        "PHEXT_SESSION_SECRET": SESSION_SECRET,
        "PHEXT_SSO_AUDIENCE": AUDIENCE,
        "PHEXT_SSO_PROVIDER_URL": "https://phext.tech",
        "PHEXT_COOKIE_SECURE": "1",
        "ENKI_PORT": str(port),
        "ENKI_DATA_DIR": data_dir,
    })
    proc = subprocess.Popen(
        [sys.executable, SERVER], env=env,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    client = Client(port)
    try:
        # Wait for the server to answer.
        deadline = time.time() + 15
        while True:
            try:
                status, _, _ = client.req("GET", "/api/session")
                if status == 200:
                    break
            except OSError:
                pass
            if time.time() > deadline:
                print("server did not come up")
                return 1
            time.sleep(0.1)

        # -- logged-out session shape -------------------------------------
        status, _, body = client.req("GET", "/api/session")
        info = json.loads(body)
        check("logged-out /api/session shape",
              status == 200 and info == {
                  "signed_in": False,
                  "sso": "https://phext.tech/api/auth/sso/enki",
                  "providers": []},
              "got %s %s" % (status, info))

        # -- logged-out dataset -> 401 -------------------------------------
        status, _, _ = client.req("GET", "/api/dataset")
        check("logged-out /api/dataset -> 401", status == 401,
              "got %s" % status)

        # -- forged assertion -> rejected ----------------------------------
        forged = mint_assertion("who-alice", "alice", "Alice", "csrf-a",
                                secret="the-wrong-secret")
        status, headers, _ = client.req(
            "GET", "/api/auth/callback?assertion=" + forged)
        check("forged assertion rejected",
              status == 403 and "phext_session=" not in
              headers.get("Set-Cookie", ";"),
              "got %s" % status)

        # -- expired assertion -> rejected ---------------------------------
        expired = mint_assertion("who-alice", "alice", "Alice", "csrf-a",
                                 lifetime=-10)
        status, headers, _ = client.req(
            "GET", "/api/auth/callback?assertion=" + expired)
        check("expired assertion rejected",
              status == 403 and "phext_session=" not in
              headers.get("Set-Cookie", ";"),
              "got %s" % status)

        # -- user 1 signs in ------------------------------------------------
        status, headers, cookie, pair1 = sign_in(
            client, "who-alice", "alice", "Alice A", "csrf-alice")
        check("callback -> 302 with session cookie",
              status == 302 and pair1.startswith("phext_session=")
              and "HttpOnly" in cookie and "SameSite=Lax" in cookie
              and "Path=/" in cookie and "Max-Age=1209600" in cookie
              and "Secure" in cookie,
              "got %s cookie=%s" % (status, cookie))
        check("callback redirects to ret path",
              headers.get("Location") == "/",
              "got %s" % headers.get("Location"))

        # -- replayed assertion -> rejected ---------------------------------
        # (sign_in minted a fresh jti; re-drive the same token shape by
        # minting one token and using it twice)
        token = mint_assertion("who-carol", "carol", "Carol", "csrf-c")
        s1, _, _ = client.req("GET", "/api/auth/callback?assertion=" + token)
        s2, _, _ = client.req("GET", "/api/auth/callback?assertion=" + token)
        check("replayed assertion rejected", s1 == 302 and s2 == 403,
              "got %s then %s" % (s1, s2))

        # -- /api/session with cookie ---------------------------------------
        status, _, body = client.req(
            "GET", "/api/session", headers={"Cookie": pair1})
        info = json.loads(body)
        check("/api/session signed_in with right who",
              status == 200 and info.get("signed_in") is True
              and info.get("who") == "who-alice"
              and info.get("handle") == "alice"
              and info.get("csrf") == "csrf-alice",
              "got %s %s" % (status, info))

        # -- first dataset is the blank slate --------------------------------
        status, _, body = client.req(
            "GET", "/api/dataset", headers={"Cookie": pair1})
        data = json.loads(body)
        check("first /api/dataset is the blank slate",
              status == 200 and data == BLANK,
              "got %s %s" % (status, data))

        # -- PUT without csrf -> 403 -----------------------------------------
        status, _, _ = client.req(
            "PUT", "/api/dataset", headers={"Cookie": pair1},
            body=json.dumps(BLANK))
        check("PUT without csrf -> 403", status == 403, "got %s" % status)

        # -- PUT then GET round-trips ----------------------------------------
        mine = dict(BLANK)
        mine["cards"] = [{"id": 1, "text": "hello enki"}]
        mine["nextId"] = 2
        status, _, body = client.req(
            "PUT", "/api/dataset",
            headers={"Cookie": pair1, "x-csrf-token": "csrf-alice"},
            body=json.dumps(mine))
        check("PUT with csrf -> ok",
              status == 200 and json.loads(body) == {"ok": True},
              "got %s %s" % (status, body))
        status, _, body = client.req(
            "GET", "/api/dataset", headers={"Cookie": pair1})
        check("GET after PUT round-trips",
              status == 200 and json.loads(body) == mine,
              "got %s %s" % (status, body))

        # -- user 2: isolation ------------------------------------------------
        status, _, _, pair2 = sign_in(
            client, "who-bob", "bob", "Bob B", "csrf-bob")
        check("second user signs in", status == 302, "got %s" % status)
        status, _, body = client.req(
            "GET", "/api/dataset", headers={"Cookie": pair2})
        data2 = json.loads(body)
        check("second user gets a DIFFERENT blank dataset",
              status == 200 and data2 == BLANK and data2 != mine,
              "got %s %s" % (status, data2))

        # -- dataset files on disk are per-who --------------------------------
        files = sorted(os.listdir(data_dir))
        expect = sorted(
            hashlib.sha256(w.encode()).hexdigest() + ".json"
            for w in ("who-alice", "who-bob"))
        check("one dataset file per who (sha256-named)",
              files == expect, "got %s want %s" % (files, expect))

        # -- logout clears the cookie -----------------------------------------
        status, headers, _ = client.req(
            "GET", "/api/auth/logout", headers={"Cookie": pair1})
        cleared = headers.get("Set-Cookie", "")
        check("logout -> 302, cookie cleared",
              status == 302 and "Max-Age=0" in cleared
              and headers.get("Location") == "/",
              "got %s cookie=%s" % (status, cleared))

        # -- unknown route -> 404 ----------------------------------------------
        status, _, _ = client.req("GET", "/api/nope")
        check("unknown route -> 404", status == 404, "got %s" % status)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()

    print()
    if FAILURES:
        print("FAILED: %d check(s): %s" % (len(FAILURES), ", ".join(FAILURES)))
        return 1
    print("ALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
