# The Enki Moonshot Pot

Every moonshot touched since 2026-10-30, as a true Enki dataset:
38 cards — the 11 planned moonshots of the registry plus 27
retroactive moonshots (shipped unplanned, recorded after the fact) —
with 13 kinship links and no ratings.

Built at EE 1243 (2026-11-28). EE 1 = 2026-11-22 00:00 CST;
EE(t) = floor((unix − 1795327200)/420) + 1.

## Files

- `moonshots.phext` — the dataset, in the Enki service's own storage
  format (see below). This file *is* a per-user Enki dataset.
- `moonshots.json` — the same dataset as the state object the Enki
  page loads: `{cards, links, pos, feed, ratings, ref, nextId,
  addsSinceRate}`, each card carrying its 9D coordinate and its
  EE-stamped coordinate history. JSON exists only on the wire; the
  phext is the storage.

## The format (from `server-rs/src/dataset.rs`, wbic16/enki@exo)

- A card's **text is a scroll at the card's own 9D coordinate**: the
  frontend's float coordinate, quantized ×1000 into phext's integer
  lattice, first three components floored at 2.
- Everything else is **per-record scrolls in the reserved 1.1.1
  region**: scalars (nextId / addsSinceRate / ratings), card metadata
  (bornEE, addedAt, storage coordinate, history length, exact float
  coordinate, one scroll per history entry), links, and map
  positions — never a JSON blob.
- `moonshots.phext` was generated from `moonshots.json` by the
  service's own `dataset::state_to_phext`, and validated by parsing
  it back with libphext 0.6.6 + `dataset::phext_to_state`: all 38
  cards round-trip exactly (text, coordinate, history, bornEE,
  addedAt), and every card's text is fetchable with
  `libphext::phext::fetch` at its recorded storage coordinate.
  320 scrolls: 3 scalars + 38 × 8 card scrolls + 13 links.

## Coordinates

- Cards c1–c11 (the registry) sit at their registry coordinates —
  their address of record — in the registry's region of the lattice.
- Cards c12–c38 (retroactive) were placed by the page's own
  placement semantics, `computeCoord(text)`: each word maps
  deterministically to a point in the 9D lattice (FNV-1a,
  components 1–11) and the card's home is the component-wise
  average. They form their own sub-cluster in the 1–11 cube,
  apart from the registry region — one pot, two neighbourhoods.
- Map positions (`pos`) replicate the page's `ensurePos` exactly:
  the blend projection of the coordinate plus the seeded jitter.

## Links, and no ratings

Links are kinship, seeded at the neutral similarity 0.5:
willbox merges rfcbox / wikibox / phccbox, phccbox is phcc's box,
libphext underpins Enki accounts, Enki Home connects to Enki
accounts / the MCP bridge / the LLM hooks, the MCP bridge connects
to the handwriting programme (doodles come from the hand), Emise
Font v3 was cut from the handwriting programme, Nova Fox build 42
pairs with its wiki, and the SQ benchmark + CW claims ledger is the
evidence pair for cwa: crazy wisdom agent.

`ratings` is 0 and `addsSinceRate` is 0: similarity rating is the
user's own act, and no user's ratings have been pre-empted. The
first swipe a user makes on any linked pair replaces the seed.

## Dropping it into a user's multiverse

Once Enki accounts are live (per-user phext datasets behind
phext.tech SSO), this pot drops in unchanged, two ways:

1. **As a file.** The service stores each user's dataset as one
   phext in its data dir, named `<sha256(who)>.phext`. Placing
   `moonshots.phext` under that name for a user makes the pot their
   dataset — the next `GET /api/dataset` assembles exactly these
   cards, links, positions, and histories.
2. **Over the wire.** `PUT /api/dataset` with `moonshots.json` as
   the body (with the session's CSRF token, as the page sends it)
   stores the same state scroll-by-scroll into the user's phext.

Either way the user opens Enki Home and finds the pot waiting:
every moonshot since 2026-10-30, in one shared region of their
multiverse, ready to be rated, bent, and doodled on.
