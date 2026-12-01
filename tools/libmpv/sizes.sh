#!/usr/bin/env bash
# Prints a file's size, raw and compressed.
set -euo pipefail
[[ -f "$1" ]] || { echo "no file $1" >&2; exit 1; }
size() { awk -v b="$1" -v n="$2" 'BEGIN { printf "%-8s %9d bytes  %5.2f MiB\n", n, b, b / 1048576 }'; }
size "$(wc -c < "$1")" raw
size "$(zstd -19 --ultra -c "$1" | wc -c)" zstd-19
size "$(zstd -22 --ultra -c "$1" | wc -c)" zstd-22
size "$(xz -9e -c "$1" | wc -c)" xz-9e
sha256sum "$1"
