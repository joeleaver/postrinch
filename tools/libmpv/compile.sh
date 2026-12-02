#!/usr/bin/env bash
# Compiles everything into /out. Run by build.sh in its container, with TARGET
# linux or windows: what differs between the two is in compile-$TARGET.sh.
#
# Each dependency is a static library in /build/stage. pkg-config sees only
# that folder, so nothing the container happens to have is linked by accident.
set -euo pipefail
# shellcheck source=ffmpeg-parts.sh
source /tools/ffmpeg-parts.sh

stage=/build/stage
src=/build/src
export SOURCE_DATE_EPOCH=1796083200 LC_ALL=C TZ=UTC PYTHONDONTWRITEBYTECODE=1
export PKG_CONFIG_LIBDIR="$stage/lib/pkgconfig" PKG_CONFIG="pkg-config --static"
export PKG_CONFIG_PATH=""
# Both define the same names; shellcheck reads Linux's.
# shellcheck source=compile-linux.sh
source "/tools/compile-$TARGET.sh"
# `-g0`: no paths or debug information in the result.
export CFLAGS="-O2 -g0$target_cflags -fvisibility=hidden -ffunction-sections -fdata-sections -ffile-prefix-map=/build=. -I$stage/include"
export CXXFLAGS="$CFLAGS"
export LDFLAGS="-L$stage/lib"
mkdir -p "$stage/lib/pkgconfig" "$stage/include" "$src"

unpack() {
  local archive
  for archive in /sources/*.tar.*; do
    tar xf "$archive" -C "$src"
  done
}

dir() { echo "$src/$1"-[0-9]*; }

meson() { python3 "$(dir meson)/meson.py" "$@"; }

# with_meson <project> [options]: static, optimised, only what is asked for.
with_meson() {
  echo "=== $1"
  local at
  at="$(dir "$1")"
  # shellcheck disable=SC2086
  meson setup "/build/$1" $at --prefix="$stage" --libdir=lib \
    --buildtype=plain --default-library="${library:-static}" --prefer-static \
    --wrap-mode=nofallback -Dauto_features=disabled -Db_ndebug=true "${meson_target[@]}" "${@:2}" \
    > "/build/$1.log" 2>&1 || { tail -40 "/build/$1.log" >&2; exit 1; }
  meson compile -C "/build/$1" -j "$JOBS" >> "/build/$1.log" 2>&1 \
    || { grep -E 'error|Error|undefined' "/build/$1.log" | head -40 >&2; tail -20 "/build/$1.log" >&2; exit 1; }
}

install_meson() { meson install -C "/build/$1" --no-rebuild >> "/build/$1.log" 2>&1; }

# with_configure <project> [options]
with_configure() {
  echo "=== $1"
  (
    # shellcheck disable=SC2046
    cd $(dir "$1")
    { ./configure --prefix="$stage" "${@:2}" && make -j "$JOBS" && make install; } \
      > "/build/$1.log" 2>&1 || { tail -40 "/build/$1.log" >&2; exit 1; }
  )
}

libplacebo() {
  # A release archive has no submodules. These are used for their headers
  # alone; libplacebo's stubs for "no Vulkan" include Vulkan's.
  # shellcheck disable=SC2046
  cp -r $(dir fast_float)/include $(dir Vulkan-Headers)/include "$stage/"
  with_meson libplacebo -Ddemos=false
  install_meson libplacebo
  # It is partly C++, and mpv is linked as C: the static C++ library by name.
  sed -i "s/^Libs:.*/& -l:$cxx_runtime/" "$stage/lib/pkgconfig/libplacebo.pc"
}

ffmpeg() {
  with_configure ffmpeg --disable-everything --disable-autodetect \
    --disable-network --disable-programs --disable-doc --disable-avdevice \
    --disable-debug --enable-pic --enable-static --disable-shared \
    --pkg-config="pkg-config" --pkg-config-flags=--static \
    --extra-cflags="$CFLAGS" --extra-ldflags="$LDFLAGS" \
    --enable-zlib --enable-libdav1d --enable-protocol=file \
    --enable-demuxer="$DEMUXERS" --enable-decoder="$DECODERS" \
    --enable-parser="$PARSERS" --enable-bsf="$BSFS" --enable-filter="$FILTERS" \
    "${ffmpeg_target[@]}"
  local config
  config="$(dir ffmpeg)/config.h"
  grep -qx '#define CONFIG_GPL 0' "$config"
  grep -qx '#define CONFIG_NONFREE 0' "$config"
  grep -qx '#define CONFIG_VERSION3 0' "$config"
  grep -qx '#define CONFIG_NETWORK 0' "$config"
  # configure only warns about a name it does not know.
  local kind name missing=0
  for kind in DEMUXER DECODER PARSER BSF FILTER; do
    local -n list="${kind}S"
    for name in ${list//,/ }; do
      grep -qix "#define CONFIG_${name}_$kind 1" "${config%.h}_components.h" \
        || { echo "ffmpeg has no $kind $name" >&2; missing=1; }
    done
  done
  ((missing == 0))
}

# mpv's link, and the library into /out, are each system's own (link_mpv).
# The options' order is kept: mpv keeps them in the library.
mpv() {
  local at change
  at="$(dir mpv)"
  for change in /tools/patches/mpv-*.patch; do
    # shellcheck disable=SC2086
    patch -p1 --fuzz=0 -d $at < "$change"
  done
  link_mpv -Dgpl=false -Dcplayer=false \
    -Dlibmpv=true -Dsysconfdir=/etc -Dbuild-date=false -Dgl=disabled \
    -Diconv="$mpv_iconv" -Dzlib=enabled -Dvector=enabled
}

unpack
with_configure zlib --static
with_meson freetype -Dzlib=system && install_meson freetype
with_meson fribidi -Ddocs=false -Dbin=false -Dtests=false && install_meson fribidi
with_meson harfbuzz -Dfreetype=enabled -Dtests=disabled -Dutilities=disabled \
  -Dsubset=disabled -Draster=disabled -Dvector=disabled -Dgpu=disabled
install_meson harfbuzz
fonts
with_configure libass --enable-static --disable-shared --disable-libunibreak \
  --enable-asm "${libass_target[@]}"
with_meson dav1d -Denable_tools=false -Denable_tests=false -Denable_asm=true
install_meson dav1d
libplacebo
ffmpeg
sound
mpv
harness
/tools/licenses.sh /out
"/tools/check-$TARGET.sh" "/out/$library_file"
