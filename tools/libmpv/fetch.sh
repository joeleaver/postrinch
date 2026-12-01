#!/usr/bin/env bash
# Downloads the sources in sources.txt into a folder, checking each one.
# Usage: fetch.sh <folder>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
into="${1:?usage: fetch.sh <folder>}"
mkdir -p "$into"
wanted=()

while read -r sum url name; do
  [[ -z "$sum" || "$sum" == \#* ]] && continue
  file="$into/${name:-${url##*/}}"
  wanted+=("$file")
  if [[ ! -f "$file" ]] || ! echo "$sum  $file" | sha256sum --check --status; then
    echo "fetching $url"
    curl -fsSL --retry 5 --retry-all-errors -o "$file.part" "$url"
    if ! echo "$sum  $file.part" | sha256sum --check --status; then
      echo "$url is not the file sources.txt names" >&2
      rm -f "$file.part"
      exit 1
    fi
    mv "$file.part" "$file"
  fi
done < "$here/sources.txt"

# An archive that is no longer listed would still be unpacked.
for file in "$into"/*.tar.*; do
  [[ " ${wanted[*]} " == *" $file "* ]] || rm -- "$file"
done
