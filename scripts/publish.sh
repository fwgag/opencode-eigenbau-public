#!/usr/bin/env bash
# Hängt Dateien an eine Ausgabe und legt die Ausgabe an, wenn es sie noch nicht gibt.
# Dateien anderer Plattformen in derselben Ausgabe bleiben erhalten.
#   scripts/publish.sh <ausgabe> <opencode-version> <datei>...
set -euo pipefail
release=$1
tag=$2
shift 2
repo=$GITHUB_REPOSITORY
exists() { gh release view "$release" --repo "$repo" > /dev/null 2>&1; }

if ! exists; then
  # Jede Ausgabe beginnt als Vorabversion. Nach der Prüfung in der Test-App wird sie freigegeben (README).
  # Baut eine zweite Plattform gleichzeitig, kann sie die Ausgabe im selben Augenblick angelegt haben.
  gh release create "$release" --repo "$repo" --target "$GITHUB_SHA" --prerelease \
    --title "OpenCode Eigenbau $release" --notes "OpenCode $tag mit eigenen Änderungen. Unterschied: git diff upstream..main -- packages/desktop" || exists
fi
gh release upload "$release" --repo "$repo" --clobber "$@"
