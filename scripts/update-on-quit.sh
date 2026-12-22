#!/usr/bin/env bash
# Legt eine Ausgabe bereit und tauscht die App, sobald „OpenCode Eigenbau“ beendet wird. Danach öffnet sie sich
# wieder. Läuft die App nicht, geschieht der Tausch sofort. Die vorige App bleibt als Rückfallversion liegen.
#   scripts/update-on-quit.sh            neueste freigegebene Ausgabe
#   scripts/update-on-quit.sh <ausgabe>  bestimmte Ausgabe
#   scripts/update-on-quit.sh --back     zurück zur vorigen App
set -euo pipefail
export PATH="$PATH:/opt/homebrew/bin:/usr/bin:/bin"
repo=fwgag/opencode-eigenbau-public
name="OpenCode Eigenbau"
asset=opencode-eigenbau-mac-arm64.zip
app="${EIGENBAU_APP:-/Applications/$name.app}"
state="${EIGENBAU_STATE:-$HOME/Library/Application Support/opencode-eigenbau}"
stage="$state/staged"
previous="$state/previous"
running() { pgrep -f "$app/Contents/MacOS/" > /dev/null; }
installed() { cat "$state/installed" 2> /dev/null || true; }

if [ "${1:-}" != --wait ]; then
  back=""
  if [ "${1:-}" = --back ]; then
    [ -d "$previous/$name.app" ] || { echo "Es liegt keine vorige App bereit." >&2; exit 1; }
    back=1
    release=$(cat "$previous/release")
  else
    release=${1:-$(gh release view --repo "$repo" --json tagName --jq .tagName)}
  fi
  mkdir -p "$state"
  if [ -d "$app" ] && [ "$(installed)" = "$release" ]; then
    echo "$release ist bereits installiert."
    exit 0
  fi
  # Ein früherer Wartender gibt auf, sobald hier eine andere Kennung steht.
  echo "$release $$" > "$state/pending"
  rm -rf "$stage"
  mkdir -p "$stage"
  if [ -n "$back" ]; then
    cp -cR "$previous/$name.app" "$stage/$name.app"
  else
    gh release download "$release" --repo "$repo" --pattern "$asset" --pattern "$asset.sha256" --dir "$stage/dl"
    (cd "$stage/dl" && shasum -a 256 -c "$asset.sha256" > /dev/null)
    /usr/bin/ditto -x -k "$stage/dl/$asset" "$stage"
    rm -rf "$stage/dl"
  fi
  codesign --verify --deep --strict "$stage/$name.app"
  # Eigene Prozessgruppe: der Wartende überlebt das Ende der App, aus der er gestartet wurde.
  /usr/bin/perl -MPOSIX -e 'exit if fork; setsid(); exec @ARGV' \
    "$0" --wait "$release" "$$" < /dev/null >> "$state/update.log" 2>&1
  echo "$release liegt bereit und wird beim Beenden der App eingespielt."
  exit 0
fi

release=$2
mine="$2 $3"
say() { echo "$(date '+%Y-%m-%d %H:%M:%S') $*"; }
say "$release liegt bereit."
while :; do
  [ "$(cat "$state/pending" 2> /dev/null || true)" = "$mine" ] || { say "$release: abgelöst."; exit 0; }
  if ! running; then
    old="$stage/old.app"
    [ ! -d "$app" ] || mv "$app" "$old"
    if running; then
      # Die App wurde im selben Augenblick wieder geöffnet: zurück und weiter warten.
      [ -d "$app" ] || mv "$old" "$app"
    elif mv "$stage/$name.app" "$app"; then
      if [ -d "$old" ]; then
        rm -rf "$previous"
        mkdir -p "$previous"
        mv "$old" "$previous/$name.app"
        installed > "$previous/release"
      fi
      printf '%s\n' "$release" > "$state/installed"
      rm -rf "$stage" "$state/pending"
      say "$release installiert."
      open "$app"
      exit 0
    else
      [ ! -d "$old" ] || mv "$old" "$app"
      say "$release: Tausch gescheitert."
      exit 1
    fi
  fi
  sleep 0.5
done
