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
