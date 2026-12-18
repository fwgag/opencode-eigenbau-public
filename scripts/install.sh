#!/usr/bin/env bash
# Installiert die neueste gebaute App nach /Applications. Die offizielle App bleibt unberührt.
#   scripts/install.sh            neueste Ausgabe
#   scripts/install.sh <ausgabe>  bestimmte Ausgabe, z. B. v2.6.3-p1a2b3c4
set -euo pipefail
repo=fwgag/opencode-eigenbau-public
name="OpenCode Eigenbau"
app="/Applications/$name.app"
asset=opencode-eigenbau-mac-arm64.zip
release=${1:-$(gh release view --repo "$repo" --json tagName --jq .tagName)}
stamp="$HOME/Library/Application Support/opencode-eigenbau/installed"

if [ -d "$app" ] && [ "$(cat "$stamp" 2> /dev/null || true)" = "$release" ]; then
  echo "$release ist bereits installiert."
  exit 0
fi
if pgrep -f "$app/Contents/MacOS/" > /dev/null; then
  echo "$name läuft. Bitte beenden und erneut starten." >&2
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gh release download "$release" --repo "$repo" --pattern "$asset" --pattern "$asset.sha256" --dir "$tmp"
(cd "$tmp" && shasum -a 256 -c "$asset.sha256" > /dev/null)
/usr/bin/ditto -x -k "$tmp/$asset" "$tmp/app"
codesign --verify --deep --strict "$tmp/app/$name.app"

old="$tmp/old.app"
[ ! -d "$app" ] || mv "$app" "$old"
if ! mv "$tmp/app/$name.app" "$app"; then
  [ ! -d "$old" ] || mv "$old" "$app"
  exit 1
fi
mkdir -p "$(dirname "$stamp")"
printf '%s\n' "$release" > "$stamp"
echo "$release installiert: $app"
