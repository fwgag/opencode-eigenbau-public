#!/usr/bin/env bash
# Holt eine OpenCode-Version und führt sie auf einem eigenen Zweig mit dem eigenen Stand zusammen.
#   scripts/update.sh          neueste offizielle Version
#   scripts/update.sh v2.6.7   bestimmte Version
# Der Zweig „upstream“ hält je Version einen unveränderten Schnappschuss von OpenCode. Endet das Zusammenführen
# mit Konflikten, bleiben sie im Arbeitsordner stehen: lösen, `git add`, `git commit`.
set -euo pipefail
cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
source=${UPSTREAM:-anomalyco/opencode}
paths=(.gitignore LICENSE packages/desktop)

tag=${1:-$(gh api "repos/$source/releases/latest" --jq .tag_name)}
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Unerwartete Version: $tag" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "Der Arbeitsordner hat offene Änderungen." >&2; exit 1; }
git rev-parse -q --verify refs/heads/upstream > /dev/null || git branch -q upstream origin/upstream 2> /dev/null || true
parent=$(git rev-parse -q --verify refs/heads/upstream || true)
have=""
[ -z "$parent" ] || have=$(git show "$parent:OPENCODE-VERSION" | cut -d' ' -f1)

if [ "$have" != "$tag" ]; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  echo "Lade OpenCode $tag"
  git clone --quiet --filter=blob:none --no-checkout --depth 1 --branch "$tag" "https://github.com/$source.git" "$tmp/src"
  git -C "$tmp/src" sparse-checkout set --no-cone "${paths[@]/#//}"
  git -C "$tmp/src" checkout --quiet
  commit=$(git -C "$tmp/src" rev-parse HEAD)
  # Die Dateien wandern unverändert herüber, ohne Umwandlung von Zeilenenden.
  git -C "$tmp/src" ls-tree -r -t HEAD "${paths[@]}" | awk '$4 != "packages" { print $3 }' | sort -u \
    | git -C "$tmp/src" pack-objects --quiet --stdout | git index-pack --stdin > /dev/null
  export GIT_INDEX_FILE="$tmp/index"
  git read-tree --prefix=packages/desktop/ "$(git -C "$tmp/src" rev-parse HEAD:packages/desktop)"
  for file in .gitignore LICENSE; do
    git update-index --add --cacheinfo "100644,$(git -C "$tmp/src" rev-parse "HEAD:$file"),$file"
  done
  git update-index --add --cacheinfo "100644,$(echo "$tag $commit" | git hash-object -w --stdin),OPENCODE-VERSION"
  snapshot=$(git commit-tree "$(git write-tree)" ${parent:+-p "$parent"} -m "OpenCode $tag")
  unset GIT_INDEX_FILE
  git update-ref refs/heads/upstream "$snapshot" ${parent:+"$parent"}
fi

if git merge-base --is-ancestor refs/heads/upstream HEAD; then
  echo "OpenCode $tag ist schon eingearbeitet."
  exit 0
fi
branch="opencode-$tag"
[ "$(git branch --show-current)" = "$branch" ] || git switch --quiet --create "$branch"
if git -c merge.conflictStyle=zdiff3 -c merge.renameLimit=20000 merge --no-ff -m "OpenCode $tag" upstream > /dev/null; then
  echo "OpenCode $tag ist ohne Konflikte auf dem Zweig $branch zusammengeführt."
else
  files=$(git diff --name-only --diff-filter=U)
  [ -n "$files" ] || exit 1
  printf '\nKonflikte in %s Dateien auf dem Zweig %s:\n%s\n' "$(wc -l <<< "$files" | tr -d ' ')" "$branch" "$files"
  exit 2
fi
