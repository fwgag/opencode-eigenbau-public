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
  # Ausgaben von anderen Zweigen sind Vorabversionen: die Installationsskripte holen sie nicht von selbst.
  pre=""
  [ "$GITHUB_REF_NAME" = main ] || pre="--prerelease"
  # Baut eine zweite Plattform gleichzeitig, kann sie die Ausgabe im selben Augenblick angelegt haben.
  gh release create "$release" --repo "$repo" --target "$GITHUB_SHA" $pre \
    --title "OpenCode Eigenbau $release" --notes "OpenCode $tag mit den Patches aus patches/." || exists
fi
gh release upload "$release" --repo "$repo" --clobber "$@"
[ "$GITHUB_REF_NAME" != main ] || gh release edit "$release" --repo "$repo" --prerelease=false > /dev/null
