#!/usr/bin/env bash
# Spielt die neueste Ausgabe ein, sobald „OpenCode Eigenbau“ beendet wird, und öffnet die App wieder.
# Die Ausgabe wird vorab geladen und entpackt, damit der Tausch beim Beenden sofort geschieht.
#   scripts/update-on-quit.sh            neueste Ausgabe
#   scripts/update-on-quit.sh <ausgabe>  bestimmte Ausgabe
set -euo pipefail
export PATH="/opt/homebrew/bin:/usr/bin:/bin:$PATH"
repo=fwgag/opencode-eigenbau-public
name="OpenCode Eigenbau"
app="/Applications/$name.app"
asset=opencode-eigenbau-mac-arm64.zip
state="$HOME/Library/Application Support/opencode-eigenbau"
release=${1:-$(gh release view --repo "$repo" --json tagName --jq .tagName)}
running() { pgrep -f "$app/Contents/MacOS/" > /dev/null; }

mkdir -p "$state"
if [ -d "$app" ] && [ "$(cat "$state/installed" 2> /dev/null || true)" = "$release" ]; then
  echo "$release ist bereits installiert."
  exit 0
fi

# Nur ein Wartender zur Zeit: ein früherer gibt auf, sobald hier eine andere Ausgabe steht.
echo "$release" > "$state/pending"
stage="$state/staged"
rm -rf "$stage"
mkdir -p "$stage/dl"
gh release download "$release" --repo "$repo" --pattern "$asset" --pattern "$asset.sha256" --dir "$stage/dl"
(cd "$stage/dl" && shasum -a 256 -c "$asset.sha256" > /dev/null)
/usr/bin/ditto -x -k "$stage/dl/$asset" "$stage/app"
rm -rf "$stage/dl"
codesign --verify --deep --strict "$stage/app/$name.app"
echo "$release liegt bereit. Warte auf das Beenden der App."

while :; do
  [ "$(cat "$state/pending" 2> /dev/null || true)" = "$release" ] || { echo "Abgelöst durch eine neuere Ausgabe."; exit 0; }
  if ! running; then
    old="$stage/old.app"
    rm -rf "$old"
    [ ! -d "$app" ] || mv "$app" "$old"
    if running; then
      # Die App wurde im selben Augenblick wieder geöffnet: zurück und weiter warten.
      [ -d "$app" ] || mv "$old" "$app"
    else
      mv "$stage/app/$name.app" "$app"
      printf '%s\n' "$release" > "$state/installed"
      rm -rf "$stage" "$state/pending"
      open -a "$app"
      echo "$release installiert."
      exit 0
    fi
  fi
  sleep 0.5
done
