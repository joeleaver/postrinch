#!/usr/bin/env bash
# Picks the libclang that env-libvpx-sys generates libvpx's bindings with,
# and prints it as LIBCLANG_PATH, for "$GITHUB_ENV" or `export`
# (docs/calls-codecs.md).
#
# Usage: tools/codecs/libclang-linux.sh >> "$GITHUB_ENV"
#
# env-libvpx-sys 5.1.3 generates them with bindgen 0.68, which can't read
# libclang 22's types: every libvpx struct comes out opaque (a lone
# `_address` field), and rinch-rtc's VP8 code fails to build with
# "no field `g_w` on type `vpx_codec_enc_cfg`". Left to itself bindgen
# loads the newest libclang installed, and Ubuntu 26.04's runners carry 20,
# 21 and 22. So this picks the newest up to MAX_LLVM that has its own
# headers (stddef.h and the rest, from libclang-common-<n>-dev), as libvpx's
# headers include them. It never falls back to a newer one: with none up
# to MAX_LLVM it fails.
#
# The pin is joeleaver/rinch#3281 (https://github.com/joeleaver/rinch/issues/3281):
# drop it, and this script, once that issue is fixed.
set -euo pipefail
MAX_LLVM=21
fail() { echo "libclang-linux.sh: $*" >&2; exit 1; }

for ((v = MAX_LLVM; v >= 11; v--)); do
    lib="/usr/lib/llvm-$v/lib"
    { compgen -G "$lib/libclang.so*" || compgen -G "$lib/libclang-[0-9]*.so*"; } > /dev/null || continue
    compgen -G "$lib/clang/*/include/stddef.h" > /dev/null || continue
    echo "libclang-linux.sh: libclang $v, in $lib" >&2
    echo "LIBCLANG_PATH=$lib"
    exit 0
done
fail "no libclang from LLVM $MAX_LLVM or older with its headers: apt-get install libclang-dev (or libclang-$MAX_LLVM-dev)"
