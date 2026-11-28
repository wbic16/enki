//! Enki dataset service.
//!
//! Assembled the way the Nova Fox wiki instance is: a phext-lattice
//! citizen, not a new invention. The lattice's `Gate`
//! (`phext_lattice::oauth`) natively owns the whole phext.tech SSO
//! consumer contract — `GET /api/session`, `GET /api/auth/callback`
//! (sealed-assertion open, audience check, jti burn, session mint),
//! `POST /api/auth/logout`, CSRF — and this service adds only what
//! Enki itself needs on top:
//!
//! * `GET /api/auth/logout` — the plain sign-out link the frontend
//!   uses; clears the `phext_session` cookie and redirects home.
//!   (The Gate's own logout is the CSRF-checked POST form.)
//! * `GET /api/dataset` / `PUT /api/dataset` — the signed-in user's
//!   own dataset, stored as a phext (see `dataset`), keyed by the
//!   session's `who`. PUT additionally demands the session's CSRF
//!   token in `x-csrf-token`, exactly as phext-edit's writes do.
//!
//! The socket loop is the same std shape phext-edit runs: one
//! thread per connection, `Connection: close`, Gate replies written
//! with the Gate's own `Reply::write_to`.

pub mod dataset;

use phext_lattice::oauth::{Gate, Reply};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const MAX_BODY: usize = 5_000_000;
const SESSION_COOKIE: &str = "phext_session";

pub struct Service {
    gate: Gate,
    data_dir: PathBuf,
    dataset_lock: Mutex<()>,
}

pub enum Out {
    /// A reply built by the Gate itself — write it with its own
    /// serializer so headers/HSTS behave exactly as phext-edit's.
    Native(Reply),
    /// A reply built by this service.
    Mine {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        content_type: &'static str,
    },
}

impl Out {
    fn json(status: u16, value: Value) -> Self {
        Out::Mine {
            status,
            headers: Vec::new(),
            body: value.to_string().into_bytes(),
            content_type: "application/json",
        }
    }

    fn error(status: u16, message: &str) -> Self {
        Out::json(status, json!({ "ok": false, "error": message }))
    }

    pub fn write_to(&self, out: &mut impl Write) {
        match self {
            Out::Native(reply) => reply.write_to(out),
            Out::Mine { status, headers, body, content_type } => {
                let mut head = format!(
                    "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
                    status,
                    status_text(*status),
                    content_type,
                    body.len()
                );
                for (name, value) in headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                let _ = out.write_all(head.as_bytes());
                let _ = out.write_all(body);
                let _ = out.flush();
            }
        }
    }
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

impl Service {
    pub fn from_env() -> Self {
        let data_dir = std::env::var("ENKI_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("data"));
        Service { gate: Gate::from_env(), data_dir, dataset_lock: Mutex::new(()) }
    }

    /// Test/embedding constructor: a Gate built from the process env
    /// (same as production) with an explicit data dir.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        Service { gate: Gate::from_env(), data_dir, dataset_lock: Mutex::new(()) }
    }

    pub fn handle(
        &self,
        method: &str,
        path: &str,
        headers: &HashMap<String, String>,
        body: &[u8],
    ) -> Out {
        let route = path.split('?').next().unwrap_or(path);

        // The frontend's sign-out is a plain link: GET, clear, home.
        // Checked before the Gate, whose own logout is the
        // CSRF-checked POST form (which keeps working untouched).
        if method == "GET" && route == "/api/auth/logout" {
            let secure = self.gate.oauth().cookie_secure();
            let cookie = format!(
                "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}",
                if secure { "; Secure" } else { "" }
            );
            return Out::Mine {
                status: 302,
                headers: vec![
                    ("Location".to_string(), "/".to_string()),
                    ("Set-Cookie".to_string(), cookie),
                ],
                body: Vec::new(),
                content_type: "text/plain",
            };
        }

        // Everything the Gate owns natively: /api/session,
        // /api/auth/callback, provider starts/callbacks, POST logout.
        if let Some(reply) = self.gate.route(method, path, headers) {
            return Out::Native(reply);
        }

        match (method, route) {
            ("GET", "/api/dataset") => {
                let Some(session) = self.gate.session(headers) else {
                    return Out::error(401, "Sign in to do that.");
                };
                let _guard = self.dataset_lock.lock().unwrap_or_else(|p| p.into_inner());
                match dataset::load(&self.data_dir, &session.who) {
                    Ok(state) => Out::json(200, state),
                    Err(e) => Out::error(500, &e),
                }
            }
            ("PUT", "/api/dataset") => {
                let Some(session) = self.gate.session(headers) else {
                    return Out::error(401, "Sign in to do that.");
                };
                let csrf = headers.get("x-csrf-token").map(String::as_str).unwrap_or("");
                if !self.gate.oauth().csrf_matches(&session, csrf) {
                    return Out::error(403, "That request did not match this sign-in.");
                }
                if body.len() > MAX_BODY {
                    return Out::error(413, "Dataset too large.");
                }
                let value: Value = match serde_json::from_slice(body) {
                    Ok(v) => v,
                    Err(_) => return Out::error(400, "Dataset must be JSON."),
                };
                if !value.is_object() || !value.get("cards").map(Value::is_array).unwrap_or(false) {
                    return Out::error(400, "Dataset must be an object with a cards array.");
                }
                let _guard = self.dataset_lock.lock().unwrap_or_else(|p| p.into_inner());
                match dataset::store(&self.data_dir, &session.who, &value) {
                    Ok(()) => Out::json(200, json!({ "ok": true })),
                    Err(e) => Out::error(400, &e),
                }
            }
            _ => Out::error(404, "not found"),
        }
    }
}

/// The accept loop: one thread per connection, `Connection: close`.
/// Shared by the binary and the contract test.
pub fn accept_loop(listener: TcpListener, service: Arc<Service>) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let svc = Arc::clone(&service);
                std::thread::spawn(move || handle_connection(stream, &svc));
            }
            Err(_) => continue,
        }
    }
}

fn handle_connection(mut stream: std::net::TcpStream, service: &Service) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    // request line
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    if method.is_empty() {
        return;
    }

    // headers (names lowercased, as phext-edit normalizes them)
    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) => {
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    headers.insert(name.trim().to_lowercase(), value.trim().to_string());
                }
                if headers.len() > 200 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    // body, by Content-Length
    let length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if length > MAX_BODY + 1024 {
        Out::error(413, "Dataset too large.").write_to(&mut stream);
        return;
    }
    let mut body = vec![0u8; length];
    if length > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }

    let out = service.handle(&method, &path, &headers, &body);
    out.write_to(&mut stream);
}
