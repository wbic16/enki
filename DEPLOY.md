# Deploy record — enki.phext.io

- EE 1226: Enki Home build committed to wbic16/enki@exo (commit 96dcdf6d,
  parent 1b98b79d). index.html sha256
  34b87469f611b8d23611bc7d8ca71fbe8465a8ca026eb943306479ff9fd36cb7 —
  byte-identical to the Enki Home artifact export (v2: neon Thanksgiving
  palette, EE-driven Enki epochs, swipe similarity, fewer horizontal lines).
- EE 1227: staged on awsbox. Docroot /sites/web/enki.phext.io/index.html
  installed; on-box local request (Host: enki.phext.io) returned HTTP 200
  with hash-matching bytes, title "Enki Home". DNS verified from
  aletheia-core: enki.phext.io -> 44.248.235.76 (awsbox).
  Vhost + cert are NOT installed: wbic16 has no sudo on awsbox. Prepared
  kit on the box at ~/enki-deploy/ (enki.phext.io.vhost modeled on
  history.phext.io; install-enki.sh modeled on install-history.sh:
  placeholder cert -> vhost -> nginx -t/reload -> certbot webroot ->
  reload -> https self-check). Will's step:
      sudo bash ~/enki-deploy/install-enki.sh
  Until then https://enki.phext.io does not answer (default vhost);
  verdict: STAGED, NOT LIVE.
- EE 1227 (2026-11-27): Scrollspace merged: Multiverse view is now the
  Connectome. Enki Home artifact v3 committed to wbic16/enki@exo on fresh
  HEAD e382a3db. index.html sha256
  bd9fb7b825cfc956449e0ce07234d122b9e5f071ecdadcfe1f20a811346b7b76 —
  byte-identical to the artifact export.
- Walk coverage (EE 1227): phext.io homepage network row links
  enki.phext.io — "Enki, your cards find their place" — live bytes
  sha256 478be79d24472270d1b70f1c6caeb2bb3a923ae99ceed9ba7f80aab12d003fd7,
  committed to wbic16/phextio@emise/landing-kit-2026-11-17 as e2e9c99f
  (parent 7539ad03). https://enki.phext.io/ added to the box's
  ~/post-deploy-check.sh URL list so deploy-all names it until it answers.
- EE 1230 (2026-11-27): worked reference examples added. Enki Home
  artifact v4 (Examples view: read-only card access to Will's phexts,
  fetched same-origin from /choose-your-own-adventure.phext and
  /singular.phext and parsed client-side) committed to wbic16/enki@exo
  on fresh HEAD a4126673. index.html sha256
  9a6c4b054d424e82ea4b7dd8ff558237694d206395ec29bffef4e5b9fa501492 —
  byte-identical to the artifact export. Reference phexts, byte-identical
  to their sources of record:
    choose-your-own-adventure.phext — 4,608,523 B — sha256
    8b7515b6fe69b35cf8047e42016cfb6ec79376804fcec2bb60d122c683a4b183
    singular.phext — 698,626 B — sha256
    4272ef8095134dbdc4a4a0cbe2931b6afdca6bf0dede387fd2f38bff10bfd29d
  deploy.sh now installs all three files into the docroot, backs up the
  previous index.html with a dated name, and verifies each hash.
- EE 1233 (2026-11-27): per-user datasets frontend. Enki Home artifact
  build with accounts fix #2 (retry overwrite path closed) committed to
  wbic16/enki@exo on fresh HEAD 1fd5a89. index.html sha256
  154b65e531a57786ba4aa33fc45cc16a01aaac35cf41bd3bd4d43ab25b3802aa —
  byte-identical to the artifact export. The page now speaks to the
  enki-api service (server-rs/, phext-lattice Gate SSO) at /api/:
  signed-in users get their own server-side dataset; logged-out users
  keep local storage; every dataset starts from a blank slate.
  Backend go-live is packaged as one sudo script on the box:
  ~/enki-deploy/enable-enki-accounts.sh (broker audience arm arrives
  via phext-lattice PR #109 — merge it to exo before running).
- EE 1241 (2026-11-28): LLM hooks for the user's own LLM via WebSockets
  (task 49.5.10/6.6.12/7.5.10). Enki Home artifact build committed to
  wbic16/enki@exo on fresh HEAD 7158a7fe. index.html sha256
  91501fb64ac0f0d58d9c4690066dac6a9791bbf645bd8bb2d489c623f324e13e —
  byte-identical to the artifact export. The page's new "Your LLM" panel
  connects out to a visitor-supplied WebSocket URL and speaks protocol 1
  (LLM-HOOKS.md); executed demo — real Chromium, real RFC6455 agent
  endpoint, 20 assertions, failures=0 — in llm-hooks-demo-transcript.txt.
  Accounts behavior unchanged (session-gated load, datasetLoaded guard,
  enki-home-v2-anon, blank slate, read-only Examples).
