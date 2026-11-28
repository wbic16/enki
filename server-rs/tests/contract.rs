//! Enki dataset service — contract test.
//!
//! Boots the real service on a scratch port, configured from the
//! environment exactly as production is, and drives it over raw
//! HTTP. Assertions are minted the way the phext.tech broker mints
//! them: the legitimate path uses phext-lattice's own
//! `Oauth::sso_assertion`; the hostile paths (expired, foreign
//! audience) are hand-sealed in the broker's wire format
//! (`base64url(json) + "." + base64url(HMAC-SHA256(secret, payload))`).
//!
//! The acceptance bar (mirroring the retired Python suite):
//! two users -> two isolated blank datasets; CSRF-less PUT -> 403;
//! forged/expired/replayed assertion -> rejected; logged-out
//! dataset access -> 401. Plus the phext-native proof: card text is
//! fetchable from the user's phext at its quantized coordinate.

use enki_api::{accept_loop, Service};
use hmac::{Hmac, Mac};
use phext_lattice::oauth::{Oauth, Session};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Once};

const SSO_SECRET: &str = "shared-sso-secret-for-contract-test";
const DATA_DIR: &str = "/tmp/enki-contract-test-data";

static INIT: Once = Once::new();
static CHECKS: AtomicUsize = AtomicUsize::new(0);
static PASSED: AtomicUsize = AtomicUsize::new(0);

fn check(name: &str, cond: bool) {
    CHECKS.fetch_add(1, Ordering::SeqCst);
    if cond {
        PASSED.fetch_add(1, Ordering::SeqCst);
        println!("PASS {name}");
    } else {
        println!("FAIL {name}");
    }
    assert!(cond, "check failed: {name}");
}

// ---------------------------------------------------------------------------
// wire helpers

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn seal(secret: &str, body: &Value) -> String {
    let payload = base64url(body.to_string().as_bytes());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(payload.as_bytes());
    format!("{payload}.{}", base64url(&mac.finalize().into_bytes()))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn sha256_hex(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

struct Resp {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

impl Resp {
    fn cookie(&self, name: &str) -> Option<String> {
        // our client merges repeated headers; set-cookie arrives once per response here
        let raw = self.headers.get("set-cookie")?;
        for part in raw.split(';') {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                if k == name {
                    return Some(v.to_string());
                }
            }
        }
        None
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

fn http(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> Resp {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).expect("write request");
    let mut raw = String::new();
    stream.read_to_string(&mut raw).expect("read response");
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut map = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            map.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    Resp { status, headers: map, body: resp_body.to_string() }
}

fn blank() -> Value {
    json!({
        "cards": [], "links": [], "pos": {}, "feed": [],
        "nextId": 1, "addsSinceRate": 0, "ratings": 0, "ref": null
    })
}

// ---------------------------------------------------------------------------

#[test]
fn enki_contract() {
    INIT.call_once(|| {
        std::env::set_var("PHEXT_PUBLIC_URL", "https://enki.example");
        std::env::set_var("PHEXT_SESSION_SECRET", "consumer-session-secret-for-contract");
        std::env::set_var("PHEXT_SSO_SECRET", SSO_SECRET);
        std::env::set_var("PHEXT_COOKIE_SECURE", "1");
        std::env::set_var("PHEXT_SSO_PROVIDER_URL", "https://phext.tech");
        std::env::set_var("PHEXT_SSO_AUDIENCE", "enki");
        std::env::set_var("PHEXT_SSO_ENKI_URL", "https://enki.example");
    });
    let _ = std::fs::remove_dir_all(DATA_DIR);
    std::fs::create_dir_all(DATA_DIR).expect("data dir");

    let service = Arc::new(Service::with_data_dir(DATA_DIR.into()));
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || accept_loop(listener, service));

    // the provider side: phext-lattice's own mint, same shared secret
    let provider = Oauth::from_env();
    let alice = Session {
        who: "github:111".into(),
        handle: "alice".into(),
        name: "Alice A".into(),
        email: "alice@example.com".into(),
        csrf: "unused".into(),
    };

    // 1. signed-out session view carries the enki SSO handoff
    let r = http(port, "GET", "/api/session", &[], "");
    let j = r.json();
    check("session: 200 signed-out", r.status == 200 && j["signed_in"] == json!(false));
    check(
        "session: sso endpoint is the enki audience",
        j["sso"] == json!("https://phext.tech/api/auth/sso/enki"),
    );

    // 2. logged-out dataset access is refused
    let r = http(port, "GET", "/api/dataset", &[], "");
    check("dataset: logged-out GET is 401", r.status == 401);

    // 3. forged assertion (valid format, tampered payload) is rejected
    let good = provider.sso_assertion("enki", &alice, false, "/").expect("mint");
    let mut forged = good.clone();
    let last = forged.pop().unwrap();
    forged.push(if last == 'A' { 'B' } else { 'A' });
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={forged}"), &[], "");
    check(
        "callback: forged assertion sets no session",
        r.cookie("phext_session").map(|v| v.is_empty()).unwrap_or(true),
    );

    // 4. expired assertion is rejected
    let expired = seal(
        SSO_SECRET,
        &json!({
            "aud": "enki", "who": "github:111", "handle": "alice", "name": "Alice A",
            "email": "alice@example.com", "editor": false, "ret": "/",
            "iat": now() - 1000, "exp": now() - 500, "jti": "expired-1"
        }),
    );
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={expired}"), &[], "");
    check(
        "callback: expired assertion sets no session",
        r.cookie("phext_session").map(|v| v.is_empty()).unwrap_or(true),
    );

    // 5. foreign-audience assertion is rejected
    let foreign = seal(
        SSO_SECRET,
        &json!({
            "aud": "wishnode", "who": "github:111", "handle": "alice", "name": "Alice A",
            "email": "alice@example.com", "editor": false, "ret": "/",
            "iat": now(), "exp": now() + 120, "jti": "foreign-1"
        }),
    );
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={foreign}"), &[], "");
    check(
        "callback: foreign-audience assertion sets no session",
        r.cookie("phext_session").map(|v| v.is_empty()).unwrap_or(true),
    );

    // 6. the genuine handoff: callback mints our own session cookie
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={good}"), &[], "");
    let cookie = r.cookie("phext_session").unwrap_or_default();
    check("callback: 302 home with session cookie", r.status == 302 && !cookie.is_empty());
    check(
        "callback: redirect target is the return path",
        r.headers.get("location").map(|v| v.as_str()) == Some("/"),
    );
    let auth: Vec<(&str, String)> = vec![("Cookie", format!("phext_session={cookie}"))];

    // 7. replaying the same assertion is refused (jti burned)
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={good}"), &[], "");
    check(
        "callback: replayed assertion sets no session",
        r.cookie("phext_session").map(|v| v.is_empty()).unwrap_or(true),
    );

    // 8. session view now reports the signed-in identity + csrf
    let r = http(port, "GET", "/api/session", &auth, "");
    let j = r.json();
    check(
        "session: signed-in as github:111 / alice",
        j["signed_in"] == json!(true) && j["who"] == json!("github:111") && j["handle"] == json!("alice"),
    );
    let csrf = j["csrf"].as_str().unwrap_or("").to_string();
    check("session: csrf issued", !csrf.is_empty());

    // 9. first dataset access creates the blank slate
    let r = http(port, "GET", "/api/dataset", &auth, "");
    check("dataset: first GET is the blank slate", r.status == 200 && r.json() == blank());
    let alice_file = format!("{DATA_DIR}/{}.phext", sha256_hex("github:111"));
    let text = std::fs::read_to_string(&alice_file).unwrap_or_default();
    check("dataset: per-user phext file exists", !text.is_empty());
    let exploded = libphext::phext::explode(&text);
    check(
        "dataset: blank phext holds no card scrolls",
        !exploded.keys().any(|c| c.y.collection == 2),
    );

    // 10. writes demand the CSRF token
    let sample = json!({
        "cards": [
            {
                "id": "c1", "text": "hello phext world",
                "coord": [1.5, 2.25, 3.125, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5],
                "history": [
                    { "ee": 1200, "coord": [1.5, 2.25, 3.125, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5], "note": "home coordinate" },
                    { "ee": 1210, "coord": [1.75, 2.25, 3.125, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5], "note": "learned" }
                ],
                "addedAt": 1795800000000i64, "bornEE": 1200
            },
            {
                "id": "c2", "text": "a second card",
                "coord": [2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5],
                "history": [
                    { "ee": 1201, "coord": [2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5], "note": "home coordinate" }
                ],
                "addedAt": 1795800001000i64, "bornEE": 1201
            }
        ],
        "links": [ { "a": "c1", "b": "c2", "sim": 0.75, "ee": 1210 } ],
        "pos": { "c1": { "x": 0.5, "y": 0.25, "vx": 0.0, "vy": 0.0, "phase": 1.5 } },
        "feed": [ { "key": "dolphin", "where": "left margin", "via": "enki.doodle.margin", "when": "dawn" } ],
        "nextId": 3, "addsSinceRate": 1, "ratings": 2,
        "ref": {
            "coord": [1.5, 2.25, 3.125, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5],
            "ee": 1210, "fromText": "hello phext world", "fromId": "c1"
        }
    });
    let r = http(port, "PUT", "/api/dataset", &auth, &sample.to_string());
    check("dataset: PUT without csrf is 403", r.status == 403);
    let wrong: Vec<(&str, String)> = vec![
        ("Cookie", format!("phext_session={cookie}")),
        ("x-csrf-token", "not-the-token".to_string()),
    ];
    let r = http(port, "PUT", "/api/dataset", &wrong, &sample.to_string());
    check("dataset: PUT with wrong csrf is 403", r.status == 403);

    // 11. a proper PUT round-trips, phext-natively
    let with_csrf: Vec<(&str, String)> = vec![
        ("Cookie", format!("phext_session={cookie}")),
        ("x-csrf-token", csrf.clone()),
    ];
    let r = http(port, "PUT", "/api/dataset", &with_csrf, &sample.to_string());
    check("dataset: PUT with csrf ok", r.status == 200 && r.json()["ok"] == json!(true));
    let r = http(port, "GET", "/api/dataset", &auth, "");
    let got = r.json();
    check("dataset: round-trip cards", got["cards"] == sample["cards"]);
    check("dataset: round-trip links", got["links"] == sample["links"]);
    check("dataset: round-trip pos", got["pos"] == sample["pos"]);
    check("dataset: round-trip feed", got["feed"] == sample["feed"]);
    check("dataset: round-trip ref", got["ref"] == sample["ref"]);
    check(
        "dataset: round-trip scalars",
        got["nextId"] == json!(3) && got["addsSinceRate"] == json!(1) && got["ratings"] == json!(2),
    );
    let text = std::fs::read_to_string(&alice_file).unwrap_or_default();
    let qc = libphext::phext::to_coordinate("1500.2250.3125/4000.5000.6000/7000.8000.9500");
    check(
        "phext: card text is a scroll at its own coordinate",
        libphext::phext::fetch(&text, qc) == "hello phext world",
    );
    let exploded = libphext::phext::explode(&text);
    check(
        "phext: metadata lives in the reserved region",
        exploded.keys().any(|c| {
            c.z.library == 1 && c.z.shelf == 1 && c.z.series == 1 && c.y.collection == 2
        }),
    );

    // 12. a second user gets a different, blank dataset
    let bob = Session {
        who: "google:222".into(),
        handle: "bob".into(),
        name: "Bob B".into(),
        email: "bob@example.com".into(),
        csrf: "unused".into(),
    };
    let assertion = provider.sso_assertion("enki", &bob, false, "/").expect("mint bob");
    let r = http(port, "GET", &format!("/api/auth/callback?assertion={assertion}"), &[], "");
    let bob_cookie = r.cookie("phext_session").unwrap_or_default();
    check("user2: callback mints a session", r.status == 302 && !bob_cookie.is_empty());
    let bob_auth: Vec<(&str, String)> = vec![("Cookie", format!("phext_session={bob_cookie}"))];
    let r = http(port, "GET", "/api/dataset", &bob_auth, "");
    check("user2: dataset is its own blank slate", r.status == 200 && r.json() == blank());
    let files: Vec<String> = std::fs::read_dir(DATA_DIR)
        .expect("read dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".phext"))
        .collect();
    check("user2: exactly two per-user phexts on disk", files.len() == 2);

    // 13. sign-out link clears the cookie
    let r = http(port, "GET", "/api/auth/logout", &auth, "");
    check(
        "logout: GET clears cookie and redirects home",
        r.status == 302
            && r.headers.get("set-cookie").map(|v| v.contains("Max-Age=0")).unwrap_or(false),
    );

    // 14. unknown routes 404
    let r = http(port, "GET", "/definitely-not-a-route", &[], "");
    check("routing: unknown path is 404", r.status == 404);

    println!(
        "ALL CHECKS PASSED ({}/{})",
        PASSED.load(Ordering::SeqCst),
        CHECKS.load(Ordering::SeqCst)
    );
}
