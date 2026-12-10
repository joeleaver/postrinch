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
# matches the download and one build-provenance attestation, whose
# certificate says it was
#   - signed by libmpv-store.yml at refs/heads/develop or refs/heads/main,
#     on a GitHub-hosted runner (the identity of the reusable workflow), and
#   - made in a run that ci.yml started for a push (buildTrigger `push`) to
#     that same branch: sourceRepositoryRef is refs/heads/develop or
#     refs/heads/main, and buildConfigURI is ci.yml at that ref,
# names that file by the asset's own name. The second point matters because
# any workflow of any branch may call libmpv-store.yml@develop and get its
# identity; only the caller fields say whose run it was. Anything with a
# token that may write the repository's contents can replace or rename an
# asset; nothing but those runs can attest one, and an attestation binds the
# name the store job gave the file to its contents. An asset that fails a
# check is a miss: the caller builds the library, and a push to `develop` or
# `main` replaces it.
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
#     Puts the asset `pack` wrote into <folder> (and the caller attested under
#     that name) into the store, unless it holds a trusted one already. Safe
#     to run in several jobs at once, so nothing serializes them: each uploads
#     under a name of its own run and renames it only once complete. Exits 0
#     when the store has the asset, 3 when GitHub refuses the token (a
#     setting to fix, not a passing failure), 1 on any other failure.
#
# Needs gh and zstd, with GH_TOKEN and GITHUB_REPOSITORY set (as in Actions);
# publish also needs GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT and GITHUB_SHA.
set -euo pipefail
tag=libmpv-builds
repo="${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY to owner/name}"
# Goes into a jq program below, so it may hold no character jq would read.
[[ "$repo" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || { echo "odd GITHUB_REPOSITORY '$repo'" >&2; exit 2; }
# The signer of a trusted attestation: libmpv-store.yml at `develop` or
# `main`. That is the reusable workflow's ref only, which its caller picks
# (`uses: ...libmpv-store.yml@develop` works from any branch), so the caller
# is checked too (caller_ok).
signer="^https://github\\.com/${repo//./\\.}/\\.github/workflows/libmpv-store\\.yml@refs/heads/(develop|main)\$"
# An upload in progress is named `<asset>.part-<run>-<attempt>`. One older
# than this is a dead run's (a store job times out after 15 minutes).
stale_part_seconds=$((6 * 3600))

asset_name() { # system hash
  [[ "$1" == linux || "$1" == windows ]] || { echo "unknown system '$1'" >&2; exit 2; }
  [[ "$2" =~ ^[0-9a-f]{64}$ ]] || { echo "not a SHA-256 hash: '$2'" >&2; exit 2; }
  echo "libmpv-$1-$2.tar.zst"
}

# Runs a gh command; when it fails, says why and returns 1, or exits 3 when
# GitHub refused the token (401/403), which no retry will change.
call() {
  local err status=0
  err="$(mktemp)"
  "$@" 2>"$err" || status=$?
  if [[ $status != 0 ]]; then
    cat "$err" >&2
    if grep -qE 'HTTP 40[13]' "$err"; then
      rm -f "$err"
      echo "GitHub refused the token: $*" >&2
      exit 3
    fi
  fi
  rm -f "$err"
  return "$status"
}

# The store's assets as "id state digest created name" lines; nothing when
# the release doesn't exist yet. Retries a failure that isn't a 404, then
# fails.
assets() {
  local tries err
  err="$(mktemp)"
  for tries in 1 2 3 4; do
    if gh api "repos/$repo/releases/tags/$tag" \
      --jq '.assets[] | "\(.id) \(.state) \(.digest // "-") \(.created_at) \(.name)"' 2>"$err"; then
      rm -f "$err"; return 0
    fi
    if grep -q 'HTTP 404' "$err"; then rm -f "$err"; return 0; fi
    cat "$err" >&2
    [[ $tries == 4 ]] || sleep $((tries * 10))
  done
  rm -f "$err"
  return 1
}

# A jq condition on one `gh attestation verify --format json` result: its
# run was ci.yml's, started by a push to `develop` or `main`, at that same
# ref. Not a branch's run, a pull request's, a dispatched or scheduled one,
# nor another workflow's that called libmpv-store.yml.
caller_ok() {
  printf '%s' '(.verificationResult.signature.certificate
    | (.sourceRepositoryRef == "refs/heads/develop" or .sourceRepositoryRef == "refs/heads/main")
    and .buildTrigger == "push"
    and .buildConfigURI == "https://github.com/'"$repo"'/.github/workflows/ci.yml@" + .sourceRepositoryRef)'
}

# A jq program over `gh attestation verify --format json`: how many subjects
# named $1 with SHA-256 $2 are in attestations whose caller is trusted. The
# subject and the caller must be in the same attestation.
trusted_count_jq() { # name sha
  printf '[.[] | select(%s) | .verificationResult.statement.subject[] | select(.name == "%s" and .digest.sha256 == "%s")] | length' \
    "$(caller_ok)" "$1" "$2"
}

# The line of the asset called $2 in listing $1, if any.
find_asset() { awk -v n="$2" '$5 == n' <<<"$1"; }

# Downloads asset $1 (a listing line) into file $2 and checks it: GitHub's
# SHA-256, then its provenance, which must name this very asset. Fails,
# saying why, otherwise.
download_trusted() {
  local id state digest created name file="$2" tries sha named
  read -r id state digest created name <<<"$1"
  if [[ "$state" != uploaded ]]; then
    echo "$name is not fully uploaded ($state)" >&2; return 1
  fi
  if [[ "$digest" != sha256:* ]]; then
    echo "$name has no SHA-256 recorded by GitHub" >&2; return 1
  fi
  sha="${digest#sha256:}"
  [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || { echo "$name: odd digest '$digest'" >&2; return 1; }
  for tries in 1 2 3 4; do
    if gh api -H 'Accept: application/octet-stream' "repos/$repo/releases/assets/$id" >"$file" &&
      echo "$sha  $file" | sha256sum --quiet --strict -c - >&2; then
      break
    fi
    if [[ $tries == 4 ]]; then
      echo "$name could not be downloaded with the SHA-256 GitHub recorded ($digest)" >&2
      return 1
    fi
    sleep $((tries * 10))
  done
  # gh verifies the signer and that some subject has the file's digest. The
  # jq then keeps only attestations from ci.yml's push runs of develop or
  # main (caller_ok), and wants a subject of this asset's own name in one of
  # them, or a genuine attested library of another hash or system, uploaded
  # under this name, would pass. Name and digest are checked above to hold
  # no character jq would read.
  if ! named="$(gh attestation verify "$file" --repo "$repo" --cert-identity-regex "$signer" \
    --deny-self-hosted-runners --format json --jq "$(trusted_count_jq "$name" "$sha")")"; then
    echo "$name ($digest) has no attestation from libmpv-store.yml on develop or main" >&2
    return 1
  fi
  if [[ ! "$named" =~ ^[1-9][0-9]*$ ]]; then
    echo "$name ($digest) is attested by libmpv-store.yml, but not in a push run of ci.yml on develop or main, or under another name: not this asset" >&2
    return 1
  fi
}

# Whether asset $1 (a listing line) is trusted, keeping nothing.
trusted() {
  local file status=0
  file="$(mktemp)"
  download_trusted "$1" "$file" || status=$?
  rm -f "$file"
  return "$status"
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

# Creates the prerelease when it doesn't exist yet. A prerelease, so never
# the "latest" release the app's updater and the site read. Two runs may race
# to create it: the loser finds it made.
ensure_release() {
  local err status=0
  err="$(mktemp)"
  gh api "repos/$repo/releases/tags/$tag" >/dev/null 2>"$err" || status=$?
  if [[ $status != 0 ]] && grep -q 'HTTP 404' "$err"; then
    rm -f "$err"
    call gh release create "$tag" --repo "$repo" --prerelease --latest=false \
      --target "${GITHUB_SHA:?}" --title "libmpv builds (CI's store)" \
      --notes "Built video libraries that CI reuses (tools/libmpv-store.sh, docs/merging.md). Not a release of Postrinch: don't publish, edit or delete it." \
      >/dev/null || call gh api "repos/$repo/releases/tags/$tag" >/dev/null
    return
  fi
  if [[ $status != 0 ]]; then
    cat "$err" >&2
    grep -qE 'HTTP 40[13]' "$err" && { rm -f "$err"; exit 3; }
  fi
  rm -f "$err"
  return "$status"
}

# Deletes uploads that dead runs left behind: `.part-` assets older than
# stale_part_seconds. A live run's is younger, so it is never touched.
drop_stale_parts() { # listing
  local id state digest created name now
  now="$(date +%s)"
  while read -r id state digest created name; do
    [[ "$name" =~ ^libmpv-(linux|windows)-[0-9a-f]{64}\.tar\.zst\.part- ]] || continue
    (( now - $(date -d "$created" +%s) > stale_part_seconds )) || continue
    echo "deleting $name, left by a dead run ($created)" >&2
    call gh api -X DELETE "repos/$repo/releases/assets/$id" || true
  done <<<"$1"
}

publish() { # system hash folder
  local name file part listing line tid="" tries
  name="$(asset_name "$1" "$2")"
  file="$3/$name"
  [[ -f "$file" ]] || { echo "no $file: run pack first" >&2; exit 2; }
  part="$name.part-${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
  ensure_release
  listing="$(assets)" || return 1
  drop_stale_parts "$listing"
  line="$(find_asset "$listing" "$name")"
  if [[ -n "$line" ]] && trusted "$line"; then
    echo "$name is already in the store" >&2; return 0
  fi

  # Uploaded under a name of this run's, so no other run sees it unfinished
  # and no two uploads share a name. The attestation names the final name.
  mkdir -p "$3/upload"
  cp "$file" "$3/upload/$part"
  call gh release upload "$tag" "$3/upload/$part" --repo "$repo" || return 1
  listing="$(assets)" || return 1
  tid="$(find_asset "$listing" "$part" | awk '{print $1}')"
  [[ -n "$tid" ]] || { echo "$part was uploaded but isn't listed" >&2; return 1; }

  # The rename is atomic: GitHub refuses it while an asset has the name. An
  # asset there is then either another run's finished one, which is kept and
  # ours dropped, or one that fails the checks: only a rename of an attested,
  # finished upload gives an asset this name, so that one is planted or
  # broken, never a live upload of ours, and it is deleted. A good asset that
  # fails a check by a passing error is replaced by ours, equally good.
  for tries in 1 2 3; do
    if call gh api -X PATCH "repos/$repo/releases/assets/$tid" -f name="$name" >/dev/null; then
      echo "$name stored" >&2; return 0
    fi
    listing="$(assets)" || break
    line="$(find_asset "$listing" "$name")"
    [[ -n "$line" ]] || continue
    # Renamed after all, its answer lost on the way.
    if [[ "$(awk '{print $1}' <<<"$line")" == "$tid" ]]; then
      echo "$name stored" >&2; return 0
    fi
    if trusted "$line"; then
      call gh api -X DELETE "repos/$repo/releases/assets/$tid" || true
      echo "$name was stored by another run meanwhile" >&2; return 0
    fi
    echo "replacing the untrusted $name in the store" >&2
    call gh api -X DELETE "repos/$repo/releases/assets/$(awk '{print $1}' <<<"$line")" || true
  done
  call gh api -X DELETE "repos/$repo/releases/assets/$tid" || true
  echo "$name could not be stored" >&2
  return 1
}

case "${1:-}" in
  has) [[ $# == 3 ]] || exit 2; fetch "$2" "$3" "" ;;
  fetch) [[ $# == 4 && -n "$4" ]] || exit 2; fetch "$2" "$3" "$4" ;;
  pack) [[ $# == 5 ]] || exit 2; pack "$2" "$3" "$4" "$5" ;;
  publish) [[ $# == 4 ]] || exit 2; publish "$2" "$3" "$4" ;;
  *) sed -n '/^# Usage:/,/^# Needs/p' "$0" >&2; exit 2 ;;
esac
