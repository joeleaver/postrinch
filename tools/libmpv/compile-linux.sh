# shellcheck shell=bash disable=SC2034,SC2154
# What only the Linux build does. Sourced by compile.sh, which defines
# stage, src and the helpers used here; these files set what it uses.
library_file=libmpv.so.2
target_cflags=" -fPIC"
cxx_runtime=libstdc++.a
mpv_iconv=enabled
meson_target=()
ffmpeg_target=()
libass_target=(--enable-fontconfig)

# PulseAudio is loaded when sound is first played (pulse/pulse_lazy.c): mpv
# is told that this is libpulse. Only libpulse's headers come from Ubuntu.
sound() {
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
fonts() {
  with_configure expat --enable-static --disable-shared --without-docbook \
    --without-examples --without-tests --without-xmlwf
  with_meson fontconfig -Dxml-backend=expat -Dcache-build=disabled \
    -Dtests-external-fonts=disabled \
    -Dbaseconfig-dir=/etc/fonts -Dtemplate-dir=/usr/share/fontconfig/conf.avail \
    -Dcache-dir=/var/cache/fontconfig -Dxml-dir=/usr/share/xml/fontconfig \
    -Ddefault-fonts-dirs=/usr/share/fonts,/usr/local/share/fonts
  DESTDIR=/build/fontconfig-root install_meson fontconfig
  cp -r "/build/fontconfig-root$stage/." "$stage/"
}

link_mpv() {
  # -Bsymbolic and --exclude-libs: what is inside is neither seen by the app
  # nor replaced by the app's own copy. libstdc++ (libplacebo, harfbuzz) and
  # libgcc are inside too.
  library=shared with_meson mpv "$@" -Dpulse=enabled \
    -Dc_link_args="$LDFLAGS -static-libgcc -Wl,-Bsymbolic -Wl,--exclude-libs,ALL -Wl,--gc-sections -Wl,-z,defs,-z,relro,-z,now,-z,noexecstack -Wl,--build-id=none"
  cp -L /build/mpv/libmpv.so.2 "/out/$library_file"
  strip --strip-unneeded "/out/$library_file"
}

harness() {
  # shellcheck disable=SC2046
  gcc -O2 -g0 -Wall -Wextra -Werror -I $(dir mpv)/include /tools/test/harness.c \
    -o /out/harness -ldl -lm
}
