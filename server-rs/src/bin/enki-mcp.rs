//! enki-mcp: the Enki MCP bridge.
//!
//! A Model Context Protocol server on stdio (newline-delimited
//! JSON-RPC 2.0), hand-rolled on the crate's existing stack —
//! serde_json for the wire, sha2 for hashing, and the library's own
//! `dataset` module for storage. No new dependencies.
//!
//! It makes real the three tools Enki's feed panel and the
//! handwriting skill have long named — `enki.doodles.latest`,
//! `enki.doodle.margin`, `enki.doodle.along` — serving the actual
//! dawn doodle pages from disk, plus `enki.dataset.get`, which reads
//! a user's real phext dataset through the same code path the HTTP
//! service uses.
//!
//! Environment:
//! * `ENKI_DOODLE_DIR` — directory holding `doodle-*.png` pages
//!   (default: `doodles`, relative to the working directory).
//! * `ENKI_DATA_DIR` — the dataset service's data dir, holding one
//!   `<sha256(who)>.phext` per user (default: `data`, as the
//!   service's own default).
//!
//! stdout carries protocol frames only; all logging goes to stderr.

use enki_api::dataset;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Write};
use std::path::PathBuf;

const PROTOCOL_VERSION: &str = "2024-11-05";

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut reader = std::io::BufReader::new(stdin.lock());
    eprintln!(
        "enki-mcp {} ready (stdio, protocol {})",
        env!("CARGO_PKG_VERSION"),
        PROTOCOL_VERSION
    );
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break, // EOF: the client hung up
            Ok(_) => {}
            Err(e) => {
                eprintln!("enki-mcp: stdin read error: {e}");
                break;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = handle_frame(trimmed) {
            if writeln!(stdout, "{response}").is_err() {
                break;
            }
            if stdout.flush().is_err() {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC layer

fn handle_frame(text: &str) -> Option<Value> {
    let frame: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {e}") }
            }));
        }
    };
    let method = frame.get("method").and_then(Value::as_str).unwrap_or("");
    let id = frame.get("id").cloned();
    let params = frame.get("params").cloned().unwrap_or(Value::Null);

    // Notifications carry no id and never get a reply.
    if id.is_none() {
        match method {
            "notifications/initialized" => eprintln!("enki-mcp: client initialized"),
            other => eprintln!("enki-mcp: ignoring notification {other}"),
        }
        return None;
    }
    let id = id.unwrap();

    let result: Value = match method {
        "initialize" => json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "enki-mcp", "version": env!("CARGO_PKG_VERSION") }
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tool_definitions() }),
        "tools/call" => call_tool(&params),
        other => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") }
            }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "enki.doodles.latest",
            "description": "The latest real dawn doodle pages (doodle-*.png) from the doodles directory, newest first — each with its file name, byte size, SHA-256, and the page image itself.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "count": { "type": "number", "description": "How many of the latest pages to return (default 3)." }
                }
            }
        },
        {
            "name": "enki.doodle.margin",
            "description": "One real doodle page for a margin, picked deterministically by the current UTC date — the same page all day.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "enki.doodle.along",
            "description": "One real doodle page to ride along a named connection between two cards; the page is chosen by sha256(connection), so a given connection always gets the same doodle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "connection": { "type": "string", "description": "The connection to doodle along, e.g. \"card A ↔ card B\"." }
                },
                "required": ["connection"]
            }
        },
        {
            "name": "enki.dataset.get",
            "description": "A user's Enki dataset, assembled from their real phext in the dataset store — the same state the enki.phext.io service serves them. A user with no dataset yet gets the blank slate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "who": { "type": "string", "description": "The user's stable identity, e.g. \"github:12345\"." }
                },
                "required": ["who"]
            }
        }
    ])
}

fn call_tool(params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let outcome = match name {
        "enki.doodles.latest" => tool_doodles_latest(&args),
        "enki.doodle.margin" => tool_doodle_margin(),
        "enki.doodle.along" => tool_doodle_along(&args),
        "enki.dataset.get" => tool_dataset_get(&args),
        other => Err(format!("unknown tool: {other}")),
    };
    match outcome {
        Ok(content) => json!({ "content": content, "isError": false }),
        Err(message) => json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true
        }),
    }
}

// ---------------------------------------------------------------------------
// doodle pages

struct Doodle {
    name: String,
    number: u64,
    bytes: Vec<u8>,
    sha256: String,
}

fn doodle_dir() -> PathBuf {
    std::env::var("ENKI_DOODLE_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("doodles"))
}

/// Every real doodle page in the doodles dir, newest (highest
/// number) first. An absent dir or an empty shelf is a clean tool
/// error — never invented content.
fn list_doodles() -> Result<Vec<Doodle>, String> {
    let dir = doodle_dir();
    if !dir.is_dir() {
        return Err(format!(
            "doodle directory not found: {} (set ENKI_DOODLE_DIR)",
            dir.display()
        ));
    }
    let mut pages: Vec<Doodle> = Vec::new();
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("read doodle dir {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(number) = name
            .strip_prefix("doodle-")
            .and_then(|rest| rest.strip_suffix(".png"))
            .and_then(|digits| digits.parse::<u64>().ok())
        else {
            continue;
        };
        let bytes = std::fs::read(entry.path()).map_err(|e| format!("read {name}: {e}"))?;
        pages.push(Doodle { name, number, sha256: sha256_hex(&bytes), bytes });
    }
    if pages.is_empty() {
        return Err(format!("no doodle pages (doodle-*.png) in {}", dir.display()));
    }
    pages.sort_by(|a, b| b.number.cmp(&a.number).then_with(|| b.name.cmp(&a.name)));
    Ok(pages)
}

fn image_content(doodle: &Doodle) -> Value {
    json!({
        "type": "image",
        "data": base64_encode(&doodle.bytes),
        "mimeType": "image/png"
    })
}

fn page_text(doodle: &Doodle) -> Value {
    json!({
        "type": "text",
        "text": format!("{} — {} bytes — sha256 {}", doodle.name, doodle.bytes.len(), doodle.sha256)
    })
}

fn tool_doodles_latest(args: &Value) -> Result<Value, String> {
    let pages = list_doodles()?;
    let count = args
        .get("count")
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
        .unwrap_or(3)
        .clamp(1, 50) as usize;
    let chosen = &pages[..count.min(pages.len())];
    let mut content = vec![json!({
        "type": "text",
        "text": format!(
            "The {} latest of {} real dawn doodle pages, newest first:",
            chosen.len(),
            pages.len()
        )
    })];
    for doodle in chosen {
        content.push(page_text(doodle));
        content.push(image_content(doodle));
    }
    Ok(Value::Array(content))
}

fn tool_doodle_margin() -> Result<Value, String> {
    let pages = list_doodles()?;
    let (y, m, d, days) = today_utc();
    let index = (days % pages.len() as i64) as usize;
    let doodle = &pages[index];
    Ok(json!([
        {
            "type": "text",
            "text": format!(
                "Margin pick for {y:04}-{m:02}-{d:02} (UTC): {} — one page per day, chosen deterministically (day {} of the epoch, page {} of {}). {} bytes — sha256 {}",
                doodle.name,
                days,
                index + 1,
                pages.len(),
                doodle.bytes.len(),
                doodle.sha256
            )
        },
        image_content(doodle)
    ]))
}

fn tool_doodle_along(args: &Value) -> Result<Value, String> {
    let connection = args
        .get("connection")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "enki.doodle.along needs a non-empty \"connection\" string".to_string())?;
    let pages = list_doodles()?;
    let digest = sha256_bytes(connection.as_bytes());
    let mut seed = [0u8; 8];
    seed.copy_from_slice(&digest[..8]);
    let index = (u64::from_be_bytes(seed) % pages.len() as u64) as usize;
    let doodle = &pages[index];
    Ok(json!([
        {
            "type": "text",
            "text": format!(
                "Along the connection \"{connection}\": {} rides it (sha256 of the connection picks page {} of {}). {} bytes — sha256 {}",
                doodle.name,
                index + 1,
                pages.len(),
                doodle.bytes.len(),
                doodle.sha256
            )
        },
        image_content(doodle)
    ]))
}

// ---------------------------------------------------------------------------
// dataset

fn tool_dataset_get(args: &Value) -> Result<Value, String> {
    let who = args
        .get("who")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "enki.dataset.get needs a non-empty \"who\" string".to_string())?;
    let dir = std::env::var("ENKI_DATA_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("data"));
    // The service's own load path: a missing user's phext is created
    // as — and returned as — the blank slate, exactly as GET
    // /api/dataset behaves for a first-time user.
    let state = dataset::load(&dir, who)?;
    let pretty = serde_json::to_string_pretty(&state).map_err(|e| format!("serialize dataset: {e}"))?;
    Ok(json!([{
        "type": "text",
        "text": format!(
            "Dataset for {who} ({}):\n{pretty}",
            dataset::user_file(&dir, who).display()
        )
    }]))
}

// ---------------------------------------------------------------------------
// small primitives (hand-rolled: no new dependencies)

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha256_bytes(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// (year, month, day, days since the Unix epoch) for today, UTC.
fn today_utc() -> (i64, u32, u32, i64) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (y, m, d, days)
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
