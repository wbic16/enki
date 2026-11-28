# Enki dataset service (server-rs)

The backend for enki.phext.io's per-user datasets, built the way the
Nova Fox wiki instance is assembled: a phext-lattice citizen, not a
new invention and not a Python stopgap.

* **Sign-in is the phext-lattice Gate's** (`phext_lattice::oauth`),
  configured from the environment like every other instance:
  `GET /api/session`, `GET /api/auth/callback` (the broker's sealed
  assertion — HMAC-SHA256, audience `enki`, 120 s TTL, single-use
  jti — opened and burned by the Gate), the sealed `phext_session`
  cookie, and CSRF are all the Gate's own code. This service adds a
  plain `GET /api/auth/logout` link (clear cookie, redirect home)
  beside the Gate's CSRF-checked POST logout.
* **Datasets are phexts.** One phext per signed-in user, named
  `<sha256(who)>.phext` in `ENKI_DATA_DIR`. Card text lives as a
  scroll at the card's own 9D coordinate; metadata, links, ratings,
  positions, feed, and scalars live as per-record scrolls in a
  reserved region (see `src/dataset.rs` for the full map). JSON is
  only the wire format between the page and this service — nothing
  is stored as JSON. First access creates the blank slate: an empty
  phext, no cards, no seeds.
* `GET /api/dataset` assembles the caller's state from their phext;
  `PUT /api/dataset` (session + `x-csrf-token` required) writes a
  new state back scroll-by-scroll.

## Run

```sh
cargo build --release
ENKI_PORT=8951 ENKI_DATA_DIR=./data ./target/release/enki-api
```

Configuration is entirely from the environment — see
`enki-api.env.example` (the phext.tech SSO variables are the same
set the wiki instance carries). `enki-api.service` is the systemd
unit template.

## Test

```sh
cargo test --test contract -- --nocapture
```

The contract test boots the real service on a scratch port and
drives the whole acceptance bar over raw HTTP: signed-out session
shape, 401 logged-out, forged/expired/foreign-audience/replayed
assertions rejected, per-user blank slates, CSRF-less PUT refused,
full state round-trip, and card text fetchable from the user's
phext at its own coordinate.
