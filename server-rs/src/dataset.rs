//! Per-user Enki datasets, stored phext-natively.
//!
//! One phext per user lives in the service data dir, named
//! `<sha256(who)>.phext`. Inside that phext:
//!
//! * A card's **text is a scroll at the card's own 9D coordinate**
//!   (the frontend's float coordinate, quantized x1000 into phext's
//!   integer lattice; components 1-3 are floored at 2 so no card can
//!   land in the reserved region below).
//! * Everything else is **per-record scrolls in the reserved region**
//!   at library.shelf.series = 1.1.1, addressed by the Y arm:
//!   - collection 1 — scalars: scroll 1 = nextId, 2 = addsSinceRate,
//!     3 = ratings, 4 = the pinned reference (ee / fromId / coord /
//!     fromText, one per line, absent = null)
//!   - collection 2 — card metadata: volume = card number (the `n`
//!     in id `c<n>`), book = field: 1 = bornEE, 2 = addedAt,
//!     3 = the storage coordinate the card's text scroll sits at,
//!     4 = history length, 5 = the card's exact current coordinate
//!     (9 floats, comma-joined), 100+i = history entry i
//!     (ee / coord / note, one per line)
//!   - collection 3 — links: volume = link index + 1, text is
//!     a / b / sim / ee, one per line
//!   - collection 4 — map positions: volume = card number, text is
//!     x / y / vx / vy / phase, one per line
//!   - collection 5 — feed: volume = feed index + 1, text is
//!     key / where / via / when, one per line
//!
//! Nothing is stored as a JSON blob. JSON exists only on the wire:
//! GET assembles the frontend's state object from the scrolls, and
//! PUT writes a received state object back scroll-by-scroll
//! (rebuilding the user's phext from the state, which the frontend
//! always sends whole).

use libphext::phext::{explode, implode, Coordinate, XCoordinate, YCoordinate, ZCoordinate};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The blank slate: the exact state a first-time user's dataset
/// assembles to. Mirrors the frontend's own empty state.
pub fn blank_state() -> Value {
    json!({
        "cards": [],
        "links": [],
        "pos": {},
        "feed": [],
        "nextId": 1,
        "addsSinceRate": 0,
        "ratings": 0,
        "ref": null
    })
}

pub fn user_file(dir: &Path, who: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(who.as_bytes());
    let digest = hasher.finalize();
    let mut name = String::with_capacity(64 + 6);
    for byte in digest.iter() {
        name.push_str(&format!("{byte:02x}"));
    }
    name.push_str(".phext");
    dir.join(name)
}

/// Load a user's dataset, creating the blank-slate phext on first
/// access (scalar scrolls only — no cards, no seeds, ever).
pub fn load(dir: &Path, who: &str) -> Result<Value, String> {
    let path = user_file(dir, who);
    if !path.exists() {
        let blank = blank_state();
        store(dir, who, &blank)?;
        return Ok(blank);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read dataset: {e}"))?;
    Ok(phext_to_state(&text))
}

/// Persist a user's whole state as their phext (atomic tmp + rename).
pub fn store(dir: &Path, who: &str, state: &Value) -> Result<(), String> {
    let text = state_to_phext(state)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create data dir: {e}"))?;
    let path = user_file(dir, who);
    let tmp = path.with_extension("phext.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("write dataset: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("rename dataset: {e}"))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// coordinate helpers

fn coord(parts: [usize; 9]) -> Coordinate {
    Coordinate {
        z: ZCoordinate { library: parts[0], shelf: parts[1], series: parts[2] },
        y: YCoordinate { collection: parts[3], volume: parts[4], book: parts[5] },
        x: XCoordinate { chapter: parts[6], section: parts[7], scroll: parts[8] },
    }
}

fn parts(c: &Coordinate) -> [usize; 9] {
    [
        c.z.library, c.z.shelf, c.z.series,
        c.y.collection, c.y.volume, c.y.book,
        c.x.chapter, c.x.section, c.x.scroll,
    ]
}

/// Quantize one float coordinate component into the integer lattice.
/// The first three components floor at 2: the reserved metadata
/// region sits at exactly 1.1.1, and no card scroll may land there.
fn quantize(v: f64, index: usize) -> usize {
    let floor = if index < 3 { 2 } else { 1 };
    if !v.is_finite() {
        return floor;
    }
    let n = (v * 1000.0).round() as i64;
    n.clamp(floor as i64, 999_999) as usize
}

fn quantize_coord(floats: &[f64; 9]) -> Coordinate {
    let mut p = [0usize; 9];
    for (i, v) in floats.iter().enumerate() {
        p[i] = quantize(*v, i);
    }
    coord(p)
}

// ---------------------------------------------------------------------------
// scalar formatting: numbers keep their JSON token, floats round-trip
// through Rust's Display (shortest round-trip representation).

fn num_to_string(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        _ => "0".to_string(),
    }
}

fn num_from_str(s: &str) -> Value {
    let s = s.trim();
    if let Ok(i) = s.parse::<i64>() {
        return json!(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        if let Some(n) = serde_json::Number::from_f64(f) {
            return Value::Number(n);
        }
    }
    json!(0)
}

fn f64_of(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn floats_of(v: &Value) -> [f64; 9] {
    let mut out = [0.0f64; 9];
    if let Some(arr) = v.as_array() {
        for (i, item) in arr.iter().take(9).enumerate() {
            out[i] = f64_of(item);
        }
    }
    out
}

fn floats_csv(floats: &[f64; 9]) -> String {
    floats.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}

fn parse_floats_csv(s: &str) -> [f64; 9] {
    let mut out = [0.0f64; 9];
    for (i, part) in s.trim().split(',').take(9).enumerate() {
        out[i] = part.trim().parse::<f64>().unwrap_or(0.0);
    }
    out
}

fn card_number(id: &str, fallback: usize) -> usize {
    id.strip_prefix('c')
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(900_000 + fallback)
}

// ---------------------------------------------------------------------------
// state -> phext

const META: [usize; 3] = [1, 1, 1]; // reserved region: library.shelf.series

fn meta(collection: usize, volume: usize, book: usize) -> Coordinate {
    coord([META[0], META[1], META[2], collection, volume, book, 1, 1, 1])
}

fn scalar(scroll: usize) -> Coordinate {
    coord([META[0], META[1], META[2], 1, 1, 1, 1, 1, scroll])
}

pub fn state_to_phext(state: &Value) -> Result<String, String> {
    let obj: &Map<String, Value> = state
        .as_object()
        .ok_or_else(|| "dataset must be a JSON object".to_string())?;
    let cards = obj
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(|| "dataset.cards must be an array".to_string())?;

    let mut map: HashMap<Coordinate, String> = HashMap::new();

    // scalars
    map.insert(scalar(1), num_to_string(obj.get("nextId").unwrap_or(&Value::Null)));
    map.insert(scalar(2), num_to_string(obj.get("addsSinceRate").unwrap_or(&Value::Null)));
    map.insert(scalar(3), num_to_string(obj.get("ratings").unwrap_or(&Value::Null)));

    // pinned reference
    if let Some(r) = obj.get("ref") {
        if !r.is_null() {
            let floats = floats_of(r.get("coord").unwrap_or(&Value::Null));
            let text = format!(
                "{}\n{}\n{}\n{}",
                num_to_string(r.get("ee").unwrap_or(&Value::Null)),
                r.get("fromId").and_then(Value::as_str).unwrap_or(""),
                floats_csv(&floats),
                r.get("fromText").and_then(Value::as_str).unwrap_or("")
            );
            map.insert(scalar(4), text);
        }
    }

    // positions, keyed by card id
    let pos = obj.get("pos").and_then(Value::as_object);

    // cards
    for (idx, card) in cards.iter().enumerate() {
        let id = card.get("id").and_then(Value::as_str).unwrap_or("");
        let num = card_number(id, idx);
        let text = card.get("text").and_then(Value::as_str).unwrap_or("");
        let floats = floats_of(card.get("coord").unwrap_or(&Value::Null));

        // the card's text scroll at its own (quantized) coordinate;
        // nudge the scroll component if another card already sits there
        let mut storage = quantize_coord(&floats);
        while map.contains_key(&storage) {
            storage.x.scroll += 1;
        }
        map.insert(storage, text.to_string());

        map.insert(meta(2, num, 1), num_to_string(card.get("bornEE").unwrap_or(&Value::Null)));
        map.insert(meta(2, num, 2), num_to_string(card.get("addedAt").unwrap_or(&Value::Null)));
        map.insert(meta(2, num, 3), storage.to_string());
        let history = card.get("history").and_then(Value::as_array).cloned().unwrap_or_default();
        map.insert(meta(2, num, 4), history.len().to_string());
        map.insert(meta(2, num, 5), floats_csv(&floats));
        for (i, entry) in history.iter().enumerate() {
            let hfloats = floats_of(entry.get("coord").unwrap_or(&Value::Null));
            let text = format!(
                "{}\n{}\n{}",
                num_to_string(entry.get("ee").unwrap_or(&Value::Null)),
                floats_csv(&hfloats),
                entry.get("note").and_then(Value::as_str).unwrap_or("")
            );
            map.insert(meta(2, num, 100 + i), text);
        }

        if let Some(p) = pos.and_then(|p| p.get(id)) {
            let text = ["x", "y", "vx", "vy", "phase"]
                .iter()
                .map(|k| f64_of(p.get(k).unwrap_or(&Value::Null)).to_string())
                .collect::<Vec<_>>()
                .join("\n");
            map.insert(meta(4, num, 1), text);
        }
    }

    // links
    if let Some(links) = obj.get("links").and_then(Value::as_array) {
        for (i, link) in links.iter().enumerate() {
            let text = format!(
                "{}\n{}\n{}\n{}",
                link.get("a").and_then(Value::as_str).unwrap_or(""),
                link.get("b").and_then(Value::as_str).unwrap_or(""),
                f64_of(link.get("sim").unwrap_or(&Value::Null)),
                num_to_string(link.get("ee").unwrap_or(&Value::Null))
            );
            map.insert(meta(3, i + 1, 1), text);
        }
    }

    // feed
    if let Some(feed) = obj.get("feed").and_then(Value::as_array) {
        for (i, item) in feed.iter().enumerate() {
            let text = ["key", "where", "via", "when"]
                .iter()
                .map(|k| item.get(k).and_then(Value::as_str).unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n");
            map.insert(meta(5, i + 1, 1), text);
        }
    }

    Ok(implode(map))
}

// ---------------------------------------------------------------------------
// phext -> state

pub fn phext_to_state(text: &str) -> Value {
    let map = explode(text);
    let get = |p: [usize; 9]| map.get(&coord(p));

    let next_id = get(parts(&scalar(1))).map(|s| num_from_str(s)).unwrap_or(json!(1));
    let adds = get(parts(&scalar(2))).map(|s| num_from_str(s)).unwrap_or(json!(0));
    let ratings = get(parts(&scalar(3))).map(|s| num_from_str(s)).unwrap_or(json!(0));

    let reference = match get(parts(&scalar(4))) {
        Some(raw) if !raw.trim().is_empty() => {
            let mut lines = raw.splitn(4, '\n');
            let ee = num_from_str(lines.next().unwrap_or("0"));
            let from_id = lines.next().unwrap_or("").to_string();
            let floats = parse_floats_csv(lines.next().unwrap_or(""));
            let from_text = lines.next().unwrap_or("").to_string();
            json!({
                "coord": floats.iter().map(|v| json!(v)).collect::<Vec<_>>(),
                "ee": ee,
                "fromText": from_text,
                "fromId": from_id
            })
        }
        _ => Value::Null,
    };

    // card numbers: any card-meta bornEE scroll (collection 2, book 1)
    let mut nums: Vec<usize> = map
        .keys()
        .filter(|c| [c.z.library, c.z.shelf, c.z.series] == META && c.y.collection == 2 && c.y.book == 1)
        .map(|c| c.y.volume)
        .collect();
    nums.sort_unstable();
    nums.dedup();

    let mut cards_out = Vec::new();
    let mut pos_out = Map::new();
    for num in &nums {
        let born = get(parts(&meta(2, *num, 1))).map(|s| num_from_str(s)).unwrap_or(json!(0));
        let added = get(parts(&meta(2, *num, 2))).map(|s| num_from_str(s)).unwrap_or(json!(0));
        let storage = get(parts(&meta(2, *num, 3)))
            .map(|s| libphext::phext::to_coordinate(s.trim()))
            .unwrap_or_default();
        let text = map.get(&storage).cloned().unwrap_or_default();
        let floats = get(parts(&meta(2, *num, 5)))
            .map(|s| parse_floats_csv(s))
            .unwrap_or_else(|| {
                let p = parts(&storage);
                let mut f = [0.0f64; 9];
                for (i, v) in p.iter().enumerate() {
                    f[i] = *v as f64 / 1000.0;
                }
                f
            });
        let hist_len = get(parts(&meta(2, *num, 4)))
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let mut history = Vec::new();
        for i in 0..hist_len {
            if let Some(raw) = get(parts(&meta(2, *num, 100 + i))) {
                let mut lines = raw.splitn(3, '\n');
                let ee = num_from_str(lines.next().unwrap_or("0"));
                let hfloats = parse_floats_csv(lines.next().unwrap_or(""));
                let note = lines.next().unwrap_or("").to_string();
                history.push(json!({
                    "ee": ee,
                    "coord": hfloats.iter().map(|v| json!(v)).collect::<Vec<_>>(),
                    "note": note
                }));
            }
        }
        let id = format!("c{num}");
        cards_out.push(json!({
            "id": id,
            "text": text,
            "coord": floats.iter().map(|v| json!(v)).collect::<Vec<_>>(),
            "history": history,
            "addedAt": added,
            "bornEE": born
        }));

        if let Some(raw) = get(parts(&meta(4, *num, 1))) {
            let vals: Vec<f64> = raw.lines().map(|l| l.trim().parse::<f64>().unwrap_or(0.0)).collect();
            let at = |i: usize| vals.get(i).copied().unwrap_or(0.0);
            pos_out.insert(
                id,
                json!({ "x": at(0), "y": at(1), "vx": at(2), "vy": at(3), "phase": at(4) }),
            );
        }
    }

    // links, in index order
    let mut link_idx: Vec<usize> = map
        .keys()
        .filter(|c| [c.z.library, c.z.shelf, c.z.series] == META && c.y.collection == 3)
        .map(|c| c.y.volume)
        .collect();
    link_idx.sort_unstable();
    link_idx.dedup();
    let mut links_out = Vec::new();
    for idx in link_idx {
        if let Some(raw) = get(parts(&meta(3, idx, 1))) {
            let mut lines = raw.splitn(4, '\n');
            let a = lines.next().unwrap_or("").to_string();
            let b = lines.next().unwrap_or("").to_string();
            let sim = lines.next().unwrap_or("0").trim().parse::<f64>().unwrap_or(0.0);
            let ee = num_from_str(lines.next().unwrap_or("0"));
            links_out.push(json!({ "a": a, "b": b, "sim": sim, "ee": ee }));
        }
    }

    // feed, in index order
    let mut feed_idx: Vec<usize> = map
        .keys()
        .filter(|c| [c.z.library, c.z.shelf, c.z.series] == META && c.y.collection == 5)
        .map(|c| c.y.volume)
        .collect();
    feed_idx.sort_unstable();
    feed_idx.dedup();
    let mut feed_out = Vec::new();
    for idx in feed_idx {
        if let Some(raw) = get(parts(&meta(5, idx, 1))) {
            let mut lines = raw.splitn(4, '\n');
            feed_out.push(json!({
                "key": lines.next().unwrap_or(""),
                "where": lines.next().unwrap_or(""),
                "via": lines.next().unwrap_or(""),
                "when": lines.next().unwrap_or("")
            }));
        }
    }

    json!({
        "cards": cards_out,
        "links": links_out,
        "pos": Value::Object(pos_out),
        "feed": feed_out,
        "nextId": next_id,
        "addsSinceRate": adds,
        "ratings": ratings,
        "ref": reference
    })
}
