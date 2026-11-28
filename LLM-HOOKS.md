# Enki LLM hooks — protocol

Task 49.5.10/6.6.12/7.5.10 (2026-11-28, EE 1241).

The Enki page provides hooks for **the visitor's own LLM/agent** over a
WebSocket. The direction matters: the visitor's agent listens at a
WebSocket URL the visitor supplies, and **the page connects out to it**
from the "Your LLM" panel. Enki hosts nothing and no data leaves the
visitor's own setup except over the socket the visitor specified.

The hooks sit on the page's state layer, so they work identically for
the anonymous localStorage pot and (once signed in) the account dataset;
the current mode is announced in `enki.hello`.

## Panel behavior

- Off by default; nothing connects until the visitor clicks Connect.
- No auto-reconnect: a closed/errored socket is shown in the status line
  and the visitor reconnects manually.
- The panel shows connection status and a short live log of hook events.

## Transport

WebSocket, JSON text frames, protocol version `1`. Inbound frames over
~256 KB are ignored. All frames are validated before touching state;
every mutation goes through the same functions the page's UI uses
(`addCard`, `ratePair`, `save`), so a misbehaving agent cannot corrupt
state or reach anything the UI cannot.

## Page → agent

On connect:

```json
{"type":"enki.hello","protocol":1,"mode":"account"|"anonymous",
 "state":{"cards":[…full card objects…],"links":[…],"ratings":0,
          "counts":{"cards":0,"links":0,"ratings":0,"feed":0}}}
```

Events, emitted as they happen (from UI actions and hook commands alike):

| type                | payload                                             |
|---------------------|-----------------------------------------------------|
| `enki.card.added`   | `card` — the full created card (id, text, 9D coord, history) |
| `enki.pair.rated`   | `a`, `b` — card ids; `score`                        |
| `enki.state.saved`  | `mode` — emitted from inside `save()` after each persistence |
| `enki.doodle.arrived` | `entry` — the feed entry just pushed              |

## Agent → page commands

Every command may carry an `id`; every command is answered with
`{"type":"enki.ack","ref":<id or null>,"ok":true|false, …}`.

| command | fields | ack on success |
|---------|--------|----------------|
| `enki.state.get` | — | `state` snapshot in the ack, plus a fresh `enki.hello`-shaped frame |
| `enki.card.add` | `text` | `card` — created through the page's real add path (page assigns the coordinate, stamps history, runs the feed-doodle cadence, settles, saves, renders) |
| `enki.card.rate` | `a`, `b` (card ids), `score` (0..1) | `link` — recorded through the page's real rating path (link create/update with sim + EE stamp, ratings count, coordinate learning, feed doodle when score ≥ 0.5, save, render) |
| `enki.doodles.latest` | `count` (optional) | `doodles` — the current feed entries, newest first |

## Errors

Unknown or malformed commands, unknown card ids, out-of-range scores,
empty card text, and commands arriving before the dataset is loaded
(account mode still booting → `"not ready"`) are all answered with
`enki.ack` `ok:false` and an `error` string. The socket layer never
throws into the page.

## Status / future legs

- This is a **page-side** surface, live in the page build as of EE 1241.
  `window.EnkiHooks` exposes `connect(url)`, `disconnect()`, and
  `status()` for the panel and for testing.
- There is **no backend WebSocket leg**: the enki-api service speaks
  HTTP only. phext-lattice (checked at rev 2efb1af, the rev server-rs
  pins) contains no reusable WebSocket code — the only "upgrade" matches
  are the CSP `upgrade-insecure-requests` header — so a future backend
  leg would be greenfield work, not a reuse.
- A live executed demo (real Chromium + real RFC6455 agent endpoint +
  the real page build, 20 assertions, failures=0) is recorded in
  `llm-hooks-demo-transcript.txt` in this repo.
