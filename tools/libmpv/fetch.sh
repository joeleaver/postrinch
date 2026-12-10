#!/usr/bin/env bash
# Downloads the files a list names into a folder, checking each one. Each line
# of the list is a SHA-256, a URL and, if the URL's last part isn't it, the
# file's name. sources.txt lists the library's sources, packages.txt the
# build container's packages.
# Usage: fetch.sh <list> <folder>
set -euo pipefail
list="${1:?usage: fetch.sh <list> <folder>}"
into="${2:?usage: fetch.sh <list> <folder>}"
mkdir -p "$into"
wanted=()

# Runs in the background: several files download at once.
fetch() {
  local sum="$1" url="$2" file="$3"
  echo "fetching $url"
  # A stalled transfer counts as a failure, so --retry tries it again.
  curl -fsSL --retry 5 --retry-all-errors --connect-timeout 30 \
    --speed-limit 10240 --speed-time 60 -o "$file.part" "$url"
  if ! echo "$sum  $file.part" | sha256sum --check --status; then
    echo "$url is not the file ${list##*/} names" >&2
    rm -f "$file.part"
    return 1
  fi
  mv "$file.part" "$file"
}

pids=()
failed=0
while read -r sum url name; do
  [[ -z "$sum" || "$sum" == \#* ]] && continue
  file="$into/${name:-${url##*/}}"
  wanted+=("$file")
  if [[ ! -f "$file" ]] || ! echo "$sum  $file" | sha256sum --check --status; then
    if (( ${#pids[@]} >= 8 )); then
      wait "${pids[0]}" || failed=1
      pids=("${pids[@]:1}")
    fi
    fetch "$sum" "$url" "$file" &
    pids+=("$!")
  fi
done < "$list"
for pid in "${pids[@]}"; do
  wait "$pid" || failed=1
done
(( failed == 0 )) || exit 1

# A file that is no longer listed would still be unpacked or installed.
shopt -s nullglob
for file in "$into"/*.tar.* "$into"/*.deb; do
  [[ " ${wanted[*]} " == *" $file "* ]] || rm -- "$file"
done
