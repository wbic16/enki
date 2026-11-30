#!/usr/bin/env bash
# enki.phext.io - box-side deploy for Enki Home.
#
# Runs ON awsbox. GitHub is the source of truth: this script pulls
# wbic16/enki@exo, installs index.html AND the two worked reference
# examples (choose-your-own-adventure.phext, singular.phext) into the
# docroot, and verifies the installed bytes hash-match the repo blobs.
# It never touches /etc/nginx or TLS - the vhost + cert are a one-time
# sudo step (see ~/enki-deploy/install-enki.sh).
#
# Usage: bash ~/enki-src/deploy.sh   (or from a fresh clone of the repo)
set -euo pipefail

SRC="${ENKI_SRC:-$HOME/enki-src}"
DOCROOT="/sites/web/enki.phext.io"
EE=$(( ($(date +%s) - 1795327200) / 420 + 1 ))
FILES="index.html choose-your-own-adventure.phext singular.phext Penny-v7s.woff2"

if [ -d "$SRC/.git" ]; then
  git -C "$SRC" fetch origin exo
  git -C "$SRC" checkout exo
  git -C "$SRC" pull --ff-only origin exo
else
  git clone --branch exo git@github.com:wbic16/enki.git "$SRC" \
    || git clone --branch exo https://github.com/wbic16/enki.git "$SRC"
fi

mkdir -p "$DOCROOT"
if [ -f "$DOCROOT/index.html" ]; then
  cp "$DOCROOT/index.html" "$DOCROOT/index.html.bak-$(date +%Y-%m-%d)"
fi
for f in $FILES; do
  install -m 644 "$SRC/$f" "$DOCROOT/$f"
done

for f in $FILES; do
  REPO_HASH="$(sha256sum "$SRC/$f" | awk '{print $1}')"
  LIVE_HASH="$(sha256sum "$DOCROOT/$f" | awk '{print $1}')"
  if [ "$REPO_HASH" != "$LIVE_HASH" ]; then
    echo "HASH MISMATCH $f repo=$REPO_HASH docroot=$LIVE_HASH" >&2
    exit 1
  fi
  echo "$f sha256=$LIVE_HASH"
done
echo "enki.phext.io deployed at EE $EE"
