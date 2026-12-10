#!/usr/bin/env bash
# The store of built video libraries: each `out/` folder tools/libmpv/build.sh
# made in CI, kept as one asset of the GitHub prerelease `libmpv-builds`,
# named by the system and the hash of tools/libmpv (libmpv-build.yml). An
# Actions cache can be pushed out by the repository's other caches; a release
# asset stays until someone deletes it. So the library is built once per
# change of tools/libmpv, not again after every eviction. This script is not
# in tools/libmpv, so changing it doesn't change that hash.
#
# Usage:
#   libmpv-store.sh fetch <linux|windows> <hash> <out folder>
#     Prints `stored=true` and fills <out folder> when the store has it,
#     `stored=false` when it hasn't, or when GitHub can't be reached (the
#     caller then builds it). A download whose SHA-256 is not the one GitHub
#     recorded for the asset is retried, then fails the step.
#   libmpv-store.sh has <linux|windows> <hash>
#     Prints `stored=true` or `stored=false` as fetch does, downloading nothing.
#   libmpv-store.sh pack <linux|windows> <hash> <out folder> <folder>
#     Writes <out folder> into <folder> as that asset: a zstd-compressed tar,
#     modes kept (the harness must stay runnable).
#   libmpv-store.sh publish <linux|windows> <hash> <folder>
#     Uploads the asset `pack` wrote into <folder>, unless the store has it.
#     Only CI on a push to `develop` or `main` publishes (libmpv-build.yml).
#
# Needs gh and zstd, with GH_TOKEN and GITHUB_REPOSITORY set (as in Actions).
set -euo pipefail
tag=libmpv-builds
repo="${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY to owner/name}"

asset_name() { # system hash
  [[ "$1" == linux || "$1" == windows ]] || { echo "unknown system '$1'" >&2; exit 2; }
  [[ "$2" =~ ^[0-9a-f]{64}$ ]] || { echo "not a SHA-256 hash: '$2'" >&2; exit 2; }
  echo "libmpv-$1-$2.tar.zst"
}

# The store's assets as "id state digest name" lines; nothing when the
# release doesn't exist yet. Retries a failure that isn't a 404, then fails.
assets() {
  local tries err
  err="$(mktemp)"
  for tries in 1 2 3 4; do
    if gh api "repos/$repo/releases/tags/$tag" \
      --jq '.assets[] | "\(.id) \(.state) \(.digest // "-") \(.name)"' 2>"$err"; then
      rm -f "$err"; return 0
    fi
    if grep -q 'HTTP 404' "$err"; then rm -f "$err"; return 0; fi
    cat "$err" >&2
    [[ $tries == 4 ]] || sleep $((tries * 10))
  done
  rm -f "$err"
  return 1
}

# The line of the asset called $2 in listing $1, if any.
find_asset() { awk -v n="$2" '$4 == n' <<<"$1"; }

fetch() { # system hash out (or "" only to ask)
  local name out="$3" listing id="" state="" digest="" file tries
  name="$(asset_name "$1" "$2")"
  if ! listing="$(assets)"; then
    echo "::warning::the libmpv store could not be read" >&2
    echo stored=false; return 0
  fi
  read -r id state digest _ < <(find_asset "$listing" "$name") || true
  if [[ -z "$id" || "$state" != uploaded ]]; then
    echo "$name is not in the store" >&2
    echo stored=false; return 0
  fi
  if [[ -z "$out" ]]; then
    echo "$name is in the store" >&2
    echo stored=true; return 0
  fi
  if [[ "$digest" != sha256:* ]]; then
    echo "::warning::$name has no SHA-256 recorded by GitHub; building instead" >&2
    echo stored=false; return 0
  fi
  file="$(mktemp)"
  for tries in 1 2 3 4; do
    if gh api -H 'Accept: application/octet-stream' "repos/$repo/releases/assets/$id" >"$file" &&
      echo "${digest#sha256:}  $file" | sha256sum --quiet --strict -c - >&2; then
      break
    fi
    if [[ $tries == 4 ]]; then
      rm -f "$file"
      echo "::error::$name could not be downloaded with the SHA-256 GitHub recorded for it ($digest)" >&2
      exit 1
    fi
    sleep $((tries * 10))
  done
  rm -rf "$out"
  mkdir -p "$out"
  tar --zstd -xf "$file" -C "$out"
  rm -f "$file"
  echo "$name ($digest) from the store into $out" >&2
  echo stored=true
}

pack() { # system hash out folder
  local name
  name="$(asset_name "$1" "$2")"
  mkdir -p "$4"
  tar --zstd -cf "$4/$name" -C "$3" .
}

publish() { # system hash folder
  local name file listing id="" state=""
  name="$(asset_name "$1" "$2")"
  file="$3/$name"
  [[ -f "$file" ]] || { echo "no $file: run pack first" >&2; exit 2; }
  if ! gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
    # A prerelease, so never the "latest" release the app's updater and the
    # site read. Two runs may race to create it: the loser finds it made.
    gh release create "$tag" --repo "$repo" --prerelease --latest=false \
      --target "${GITHUB_SHA:?}" --title "libmpv builds (CI's store)" \
      --notes "Built video libraries that CI reuses (tools/libmpv-store.sh, docs/merging.md). Not a release of Postrinch: don't publish, edit or delete it." \
      || gh release view "$tag" --repo "$repo" >/dev/null
  fi
  listing="$(assets)"
  read -r id state _ < <(find_asset "$listing" "$name") || true
  if [[ "$state" == uploaded ]]; then
    echo "$name is already in the store" >&2; return 0
  fi
  if [[ -n "$id" ]]; then
    # An upload that never finished holds the name; it is no library.
    echo "removing the unfinished upload of $name ($state)" >&2
    gh api -X DELETE "repos/$repo/releases/assets/$id"
  fi
  if ! gh release upload "$tag" "$file" --repo "$repo"; then
    # Another run of the same hash may have uploaded it in the meantime.
    listing="$(assets)"
    read -r id state _ < <(find_asset "$listing" "$name") || true
    [[ "$state" == uploaded ]] || { echo "::error::$name could not be stored" >&2; exit 1; }
  fi
  echo "$name stored" >&2
}

case "${1:-}" in
  has) [[ $# == 3 ]] || exit 2; fetch "$2" "$3" "" ;;
  fetch) [[ $# == 4 && -n "$4" ]] || exit 2; fetch "$2" "$3" "$4" ;;
  pack) [[ $# == 5 ]] || exit 2; pack "$2" "$3" "$4" "$5" ;;
  publish) [[ $# == 4 ]] || exit 2; publish "$2" "$3" "$4" ;;
  *) sed -n '/^# Usage:/,/^# Needs/p' "$0" >&2; exit 2 ;;
esac
