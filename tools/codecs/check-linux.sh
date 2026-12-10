#!/usr/bin/env bash
# Checks that programs carry their codecs (docs/calls-codecs.md): none of
# them asks the system for libvpx, OpenH264 or Opus, which are built in
# (OpenH264 and Opus from source, libvpx linked statically).
#
# Usage: tools/codecs/check-linux.sh <program>...
set -euo pipefail
export LC_ALL=C
status=0
for program in "$@"; do
  needed="$(readelf -dW "$program" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
  echo "$(basename "$program") needs: $needed"
  for n in $needed; do
    case "$n" in
      libvpx.so* | libopenh264.so* | libopus.so*)
        echo "check-linux.sh: $program needs $n, which must be built in" >&2
        status=1 ;;
    esac
  done
done
exit "$status"
