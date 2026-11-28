# enki-mcp — the Enki MCP bridge

A Model Context Protocol server (stdio transport, newline-delimited
JSON-RPC 2.0, protocol `2024-11-05`) that makes real the tools Enki's
feed panel and the handwriting skill have long named. Before this
binary existed, the page printed those tool names as static text over
a hardcoded local pen engine; now they execute against real data:

| Tool | What it does |
| --- | --- |
| `enki.doodles.latest` `{count?}` | The latest real dawn doodle pages (`doodle-*.png`), newest first — file name, byte size, SHA-256, and the page as MCP image content for each. |
| `enki.doodle.margin` `{}` | One real doodle page for a margin, picked deterministically by the current UTC date — the same page all day. |
| `enki.doodle.along` `{connection}` | One real doodle page to ride along a named connection; `sha256(connection)` picks the page, so a connection always gets the same doodle. |
| `enki.dataset.get` `{who}` | A user's Enki dataset, assembled from their real phext in the dataset store via the same `dataset` module the HTTP service uses. A user with no dataset yet gets the blank slate. |

The JSON-RPC layer is hand-rolled on the crate's existing stack
(serde_json, sha2, libphext via `enki_api::dataset`) — no new
dependencies. stdout carries protocol frames only; logging goes to
stderr. A missing doodle directory or an empty shelf is a clean tool
error, never invented content.

## Run

```sh
cargo build --release            # builds enki-api and enki-mcp
ENKI_DOODLE_DIR=/path/to/doodles \
ENKI_DATA_DIR=/path/to/enki-data \
  ./target/release/enki-mcp      # then speak JSON-RPC on stdio
```

* `ENKI_DOODLE_DIR` — directory holding `doodle-*.png` pages
  (default: `doodles`, relative to the working directory).
* `ENKI_DATA_DIR` — the dataset service's data dir, one
  `<sha256(who)>.phext` per user (default: `data`, the service's own
  default).

Any MCP client that speaks stdio can drive it: `initialize`,
`notifications/initialized`, `tools/list`, `tools/call`, `ping`.

## Status

**Staging.** The bridge is built and demoed end to end against the
real dataset store and the real doodle pages (see
`mcp-demo-transcript.txt` in this directory for the captured live
run). It is not yet wired into production: enki.phext.io's per-user
accounts go-live is a separate step, and pointing the bridge at the
production data dir belongs to that step, not this one.
