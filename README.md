# Enki

The home of Enki Cards — Exocortical Anki.

- Domain: https://enki.phext.io
- Repo: https://github.com/wbic16/enki (branch of record: `exo`)
- Source of truth: this repo. Deploys pull from GitHub; the box never holds the source.

## What Enki is

Cards you just type. Enki sorts and filters them by holographic (phext)
positioning, periodically asks you to rate card similarity only — swipe
right for same world, swipe left for far apart — and your personal
multiverse evolves: card coordinates are EE-stamped and change over time
as the system learns who you are, and any historical coordinate stays
leverageable. Penelope's dawn doodles ride the margins and the
connections, served via MCP.

## State of this build

Prototype. The multiverse lives on-device (browser local storage);
production sync through phext.tech SSO is the next layer. `index.html`
is the self-contained Enki Home build, exported from the Enki Home
artifact and committed byte-identical.

## Deploy

`deploy.sh` runs on awsbox: it pulls this repo from GitHub, installs
`index.html` into the docroot `/sites/web/enki.phext.io`, and verifies
the installed bytes against the repo blob by SHA-256.

Deploy record: see DEPLOY.md. (First staging at EE 1226.)
