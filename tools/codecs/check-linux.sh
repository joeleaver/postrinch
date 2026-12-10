#!/usr/bin/env bash
# Checks that programs carry their codecs (docs/calls-codecs.md): none of
# them asks the system for libvpx, OpenH264 or Opus, which are built in
# (OpenH264 and Opus from source, libvpx linked statically).
#
# Every program must list the C library among what it needs, so a program
# readelf could not read, or one that lists nothing, fails rather than
# passing on an empty list. A program named after --calls links calls'
# media, so it must also carry libvpx's VP8 encoder and OpenH264 inside
# it: their own strings, which are in the program only when the code is
# (a libvpx linked dynamically leaves them in libvpx.so). The shipped
# programs don't link calls until the window does (PR 4), so until then
# they are checked without it.
#
# Usage: tools/codecs/check-linux.sh [--calls] <program> [[--calls] <program>]...
set -euo pipefail
export LC_ALL=C
fail() { echo "check-linux.sh: $*" >&2; status=1; }

# Text the codecs' own code uses: libvpx's VP8 encoder's name, and what
# OpenH264's encoder and decoder log as they start. Each is in the program
# only when that code is linked. Never a string the code doesn't use, such
# as OpenH264's "OpenH264 version:" constant: a compiler keeps or drops
# unused data as it likes (GCC keeps it in a debug build, MSVC doesn't).
CARRIED=(
  "WebM Project VP8 Encoder"
  "CWelsH264SVCEncoder::InitEncoder(), openh264 codec version"
  "CWelsDecoder::init_decoder(), openh264 codec version"
)

status=0
calls=0
[ "$#" -gt 0 ] || { echo "usage: check-linux.sh [--calls] <program>..." >&2; exit 2; }
for arg in "$@"; do
  if [ "$arg" = --calls ]; then
    calls=1
    continue
  fi
  program="$arg"
  needed="$(readelf -dW "$program" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
  echo "$(basename "$program") needs: $needed"
  case " $needed " in
    *" libc.so.6 "*) ;;
    *) fail "$program does not list libc.so.6: not a program this can check" ;;
  esac
  for n in $needed; do
    case "$n" in
      libvpx.so* | libopenh264.so* | libopus.so*)
        fail "$program needs $n, which must be built in" ;;
    esac
  done
  if [ "$calls" = 1 ]; then
    for name in "${CARRIED[@]}"; do
      if grep -qaF "$name" "$program"; then
        echo "$(basename "$program") carries \"$name\""
      else
        fail "$program does not carry \"$name\": that codec is not built in"
      fi
    done
  fi
  calls=0
done
[ "$calls" = 0 ] || fail "--calls names no program"
exit "$status"
