#!/usr/bin/env bash
# The store of built video libraries: each `out/` folder tools/libmpv/build.sh
# made in CI, kept as one asset of the GitHub prerelease `libmpv-builds`,
# named by the system and the hash of tools/libmpv (libmpv-build.yml). An
# Actions cache can be pushed out by the repository's other caches; a release
# asset stays until someone deletes it. So the library is built once per
# change of tools/libmpv, not again after every eviction. This script is not
# in tools/libmpv, so changing it doesn't change that hash.
#
# Trust (docs/merging.md): an asset is used only when GitHub's SHA-256 for it
# matches the download and a build-provenance attestation says
# libmpv-build.yml made it, on a GitHub-hosted runner, in a run of `develop`
# or `main`. Anything with a token that may write the repository's contents
# can replace an asset; nothing but those runs can attest one. An asset that
# fails either check is a miss: the caller builds the library, and a push to
# `develop` or `main` then replaces it.
#
# Usage:
#   libmpv-store.sh fetch <linux|windows> <hash> <out folder>
#     Prints `stored=true` and fills <out folder> when the store has a
#     trusted asset, `stored=false` otherwise, also when GitHub can't be
#     reached (the caller then builds it).
#   libmpv-store.sh has <linux|windows> <hash>
#     Prints `stored=true` or `stored=false` as fetch does, extracting nothing.
#   libmpv-store.sh pack <linux|windows> <hash> <out folder> <folder>
#     Writes <out folder> into <folder> as that asset: a zstd-compressed tar,
#     modes kept (the harness must stay runnable).
#   libmpv-store.sh publish <linux|windows> <hash> <folder>
#     Uploads the asset `pack` wrote into <folder> (and the caller attested)
#     unless the store has a trusted one, replacing an untrusted or unfinished
#     one. Only libmpv-build.yml's store jobs publish, one at a time per asset
#     (their `concurrency`), on a push to `develop` or `main`.
#
# Needs gh and zstd, with GH_TOKEN and GITHUB_REPOSITORY set (as in Actions).
set -euo pipefail
tag=libmpv-builds
repo="${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY to owner/name}"
# The certificate of a trusted attestation: libmpv-build.yml, called from a
# run of `develop` or `main` (a local reusable workflow runs at its caller's
# ref, which the identity carries).
signer="^https://github\\.com/${repo//./\\.}/\\.github/workflows/libmpv-build\\.yml@refs/heads/(develop|main)\$"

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

# Downloads asset $1 (an "id state digest name" line) into file $2 and checks
# it: GitHub's SHA-256, then its provenance. Fails, saying why, otherwise.
download_trusted() {
  local id state digest name file="$2" tries
  read -r id state digest name <<<"$1"
  if [[ "$state" != uploaded ]]; then
    echo "$name is not fully uploaded ($state)" >&2; return 1
  fi
  if [[ "$digest" != sha256:* ]]; then
    echo "$name has no SHA-256 recorded by GitHub" >&2; return 1
  fi
  for tries in 1 2 3 4; do
    if gh api -H 'Accept: application/octet-stream' "repos/$repo/releases/assets/$id" >"$file" &&
      echo "${digest#sha256:}  $file" | sha256sum --quiet --strict -c - >&2; then
      break
    fi
    if [[ $tries == 4 ]]; then
      echo "$name could not be downloaded with the SHA-256 GitHub recorded ($digest)" >&2
      return 1
    fi
    sleep $((tries * 10))
  done
  if ! gh attestation verify "$file" --repo "$repo" --cert-identity-regex "$signer" \
    --deny-self-hosted-runners >/dev/null; then
    echo "$name ($digest) has no attestation from libmpv-build.yml on develop or main" >&2
    return 1
  fi
}

# Extracts tar $1 into a fresh folder $2, refusing absolute paths and `..`.
extract() {
  local entries
  entries="$(tar --zstd -tf "$1")" || return 1
  if grep -qE '^/|(^|/)\.\.(/|$)' <<<"$entries"; then
    echo "the asset holds an absolute path or '..'; refused" >&2; return 1
  fi
  rm -rf "$2"
  mkdir -p "$2" || return 1
  tar --zstd -xf "$1" -C "$2" --no-same-owner
}

fetch() { # system hash out (or "" only to ask)
  local name out="$3" listing line file
  name="$(asset_name "$1" "$2")"
  if ! listing="$(assets)"; then
    echo "::warning::the libmpv store could not be read" >&2
    echo stored=false; return 0
  fi
  line="$(find_asset "$listing" "$name")"
  if [[ -z "$line" ]]; then
    echo "$name is not in the store" >&2
    echo stored=false; return 0
  fi
  file="$(mktemp)"
  if ! download_trusted "$line" "$file"; then
    rm -f "$file"
    echo "::warning::$name in the store is not trusted; not using it" >&2
    echo stored=false; return 0
  fi
  if [[ -n "$out" ]] && ! extract "$file" "$out"; then
    rm -f "$file"
    rm -rf "$out"
    echo "::warning::$name could not be extracted; not using it" >&2
    echo stored=false; return 0
  fi
  rm -f "$file"
  echo "$name is in the store${out:+, now in $out}" >&2
  echo stored=true
}

pack() { # system hash out folder
  local name
  name="$(asset_name "$1" "$2")"
  mkdir -p "$4"
  tar --zstd -cf "$4/$name" -C "$3" .
}

publish() { # system hash folder
  local name file listing line id="" state="" check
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
  line="$(find_asset "$listing" "$name")"
  if [[ -n "$line" ]]; then
    check="$(mktemp)"
    if download_trusted "$line" "$check"; then
      rm -f "$check"
      echo "$name is already in the store" >&2; return 0
    fi
    rm -f "$check"
    # Untrusted or unfinished. Only one store job per asset runs at a time,
    # so no live upload is behind it.
    read -r id state _ <<<"$line"
    echo "replacing $name ($state) in the store" >&2
    gh api -X DELETE "repos/$repo/releases/assets/$id"
  fi
  gh release upload "$tag" "$file" --repo "$repo"
  echo "$name stored" >&2
}

case "${1:-}" in
  has) [[ $# == 3 ]] || exit 2; fetch "$2" "$3" "" ;;
  fetch) [[ $# == 4 && -n "$4" ]] || exit 2; fetch "$2" "$3" "$4" ;;
  pack) [[ $# == 5 ]] || exit 2; pack "$2" "$3" "$4" "$5" ;;
  publish) [[ $# == 4 ]] || exit 2; publish "$2" "$3" "$4" ;;
  *) sed -n '/^# Usage:/,/^# Needs/p' "$0" >&2; exit 2 ;;
esac
