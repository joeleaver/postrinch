#!/usr/bin/env bash
# Stages the system's static libvpx (libvpx-dev's libvpx.a and headers)
# in <out>, and prints the environment that makes libvpx-native-sys link it
# statically, for "$GITHUB_ENV" or `export`: a build then needs no libvpx
# on the machine that runs it (docs/calls-codecs.md).
#
# Usage: tools/codecs/libvpx-linux.sh <out> >> "$GITHUB_ENV"
#
# libvpx.a is copied rather than linked from the system's folder, so the
# link search path names a folder that holds libvpx alone.
set -euo pipefail
out="${1:?usage: libvpx-linux.sh <out>}"
fail() { echo "libvpx-linux.sh: $*" >&2; exit 1; }

pkg-config --exists vpx || fail "no libvpx: apt-get install libvpx-dev"
includedir="$(pkg-config --variable=includedir vpx)"
version="$(pkg-config --modversion vpx)"
# Where the C compiler finds it: Debian's and Ubuntu's vpx.pc name /usr/lib,
# while the archive is in the multiarch folder.
archive="$("${CC:-cc}" -print-file-name=libvpx.a)"
[[ "$archive" == /* && -f "$archive" ]] || fail "no libvpx.a: libvpx-dev ships it"
[[ -f "$includedir/vpx/vpx_encoder.h" ]] || fail "no libvpx headers in $includedir"

mkdir -p "$out/lib"
cp "$archive" "$out/lib/libvpx.a"
out="$(cd "$out" && pwd)"
echo "libvpx-linux.sh: libvpx $version, static, from $archive" >&2
echo "VPX_LIB_DIR=$out/lib"
echo "VPX_INCLUDE_DIR=$includedir"
echo "VPX_VERSION=$version"
echo "VPX_STATIC=1"
