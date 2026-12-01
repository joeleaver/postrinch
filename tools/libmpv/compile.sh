#!/usr/bin/env bash
# Compiles everything into /out/libmpv.so.2. Run by build.sh in its container.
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
# `-g0`: no paths or debug information in the result.
export CFLAGS="-O2 -g0 -fPIC -fvisibility=hidden -ffunction-sections -fdata-sections -ffile-prefix-map=/build=. -I$stage/include"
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
    --wrap-mode=nofallback -Dauto_features=disabled -Db_ndebug=true "${@:2}" \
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

# PulseAudio is loaded when sound is first played (pulse/pulse_lazy.c): mpv
# is told that this is libpulse. Only libpulse's headers come from Ubuntu.
pulse_lazy() {
  echo "=== pulse_lazy"
  # shellcheck disable=SC2086
  gcc -Wall -Wextra -Werror $CFLAGS -c /tools/pulse/pulse_lazy.c -o /build/pulse_lazy.o
  # A name libpulse does not export would leave every computer silent.
  local name names
  names="$(nm -D --defined-only /usr/lib/x86_64-linux-gnu/libpulse.so.0)"
  while read -r name; do
    grep -qE " T $name(@|\$)" <<< "$names" \
      || { echo "libpulse has no $name" >&2; exit 1; }
  done < <(sed -n 's/^PA(\(.*\))$/\1/p' /tools/pulse/pulse_symbols.h)
  ar rcsD "$stage/lib/libpulse-lazy.a" /build/pulse_lazy.o
  cat > "$stage/lib/pkgconfig/libpulse.pc" <<PC
Name: libpulse
Description: libpulse, loaded at run time
Version: 16.1
Cflags: -I/usr/include
Libs: -L$stage/lib -lpulse-lazy
PC
}

# fontconfig reads the system's own configuration, so subtitles use its
# fonts. Nothing of the one built here is installed outside the stage.
fontconfig() {
  with_meson fontconfig -Dxml-backend=expat -Dcache-build=disabled \
    -Dtests-external-fonts=disabled \
    -Dbaseconfig-dir=/etc/fonts -Dtemplate-dir=/usr/share/fontconfig/conf.avail \
    -Dcache-dir=/var/cache/fontconfig -Dxml-dir=/usr/share/xml/fontconfig \
    -Ddefault-fonts-dirs=/usr/share/fonts,/usr/local/share/fonts
  DESTDIR=/build/fontconfig-root install_meson fontconfig
  cp -r "/build/fontconfig-root$stage/." "$stage/"
}

libplacebo() {
  # A release archive has no submodules. These are used for their headers
  # alone; libplacebo's stubs for "no Vulkan" include Vulkan's.
  # shellcheck disable=SC2046
  cp -r $(dir fast_float)/include $(dir Vulkan-Headers)/include "$stage/"
  with_meson libplacebo -Ddemos=false
  install_meson libplacebo
  # It is partly C++, and mpv is linked as C: the static libstdc++ by name.
  sed -i 's/^Libs:.*/& -l:libstdc++.a/' "$stage/lib/pkgconfig/libplacebo.pc"
}

ffmpeg() {
  with_configure ffmpeg --disable-everything --disable-autodetect \
    --disable-network --disable-programs --disable-doc --disable-avdevice \
    --disable-debug --enable-pic --enable-static --disable-shared \
    --pkg-config="pkg-config" --pkg-config-flags=--static \
    --extra-cflags="$CFLAGS" --extra-ldflags="$LDFLAGS" \
    --enable-zlib --enable-libdav1d --enable-protocol=file \
    --enable-demuxer="$DEMUXERS" --enable-decoder="$DECODERS" \
    --enable-parser="$PARSERS" --enable-bsf="$BSFS" --enable-filter="$FILTERS"
  # shellcheck disable=SC2046
  local config
  config="$(echo $(dir ffmpeg)/config.h)"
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

mpv() {
  local at
  at="$(dir mpv)"
  # shellcheck disable=SC2086
  patch -p1 --fuzz=0 -d $at < /tools/patches/mpv-libmpv-sw-rotate.patch
  # -Bsymbolic and --exclude-libs: what is inside is neither seen by the app
  # nor replaced by the app's own copy. libstdc++ (libplacebo, harfbuzz) and
  # libgcc are inside too.
  library=shared with_meson mpv -Dgpl=false -Dcplayer=false \
    -Dlibmpv=true -Dsysconfdir=/etc -Dbuild-date=false -Dgl=disabled -Diconv=enabled \
    -Dzlib=enabled -Dvector=enabled -Dpulse=enabled \
    -Dc_link_args="$LDFLAGS -static-libgcc -Wl,-Bsymbolic -Wl,--exclude-libs,ALL -Wl,--gc-sections -Wl,-z,defs,-z,relro,-z,now,-z,noexecstack -Wl,--build-id=none"
  cp -L /build/mpv/libmpv.so.2 /out/libmpv.so.2
  strip --strip-unneeded /out/libmpv.so.2
}

harness() {
  # shellcheck disable=SC2046
  gcc -O2 -g0 -Wall -Wextra -Werror -I $(dir mpv)/include /tools/test/harness.c \
    -o /out/harness -ldl -lm
}

unpack
with_configure zlib --static
with_configure expat --enable-static --disable-shared --without-docbook \
  --without-examples --without-tests --without-xmlwf
with_meson freetype -Dzlib=system && install_meson freetype
with_meson fribidi -Ddocs=false -Dbin=false -Dtests=false && install_meson fribidi
with_meson harfbuzz -Dfreetype=enabled -Dtests=disabled -Dutilities=disabled \
  -Dsubset=disabled -Draster=disabled -Dvector=disabled -Dgpu=disabled
install_meson harfbuzz
fontconfig
with_configure libass --enable-static --disable-shared --disable-libunibreak \
  --enable-fontconfig --enable-asm
with_meson dav1d -Denable_tools=false -Denable_tests=false -Denable_asm=true
install_meson dav1d
libplacebo
ffmpeg
pulse_lazy
mpv
harness
/tools/licenses.sh /out
/tools/check.sh /out/libmpv.so.2
