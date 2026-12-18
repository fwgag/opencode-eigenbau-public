#!/usr/bin/env bash
# Holt den Desktop-Teil einer OpenCode-Version und spielt die Patches ein.
#   scripts/fetch-upstream.sh <tag> <zielordner>
set -euo pipefail
tag=$1
dest=$2
root=$(cd "$(dirname "$0")/.." && pwd)
git clone --quiet --filter=blob:none --no-checkout --depth 1 --branch "$tag" \
  "https://github.com/${UPSTREAM:-anomalyco/opencode}.git" "$dest"
cd "$dest"
git sparse-checkout set --no-cone '/.gitignore' '/packages/desktop/'
git checkout --quiet
for patch in "$root"/patches/*.patch; do
  echo "Patch: $(basename "$patch")"
  git apply --3way "$patch"
done
