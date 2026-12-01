#!/usr/bin/env bash
# The licenses of what is inside the library and the source bundle the LGPL
# asks for, both into a folder. Run by compile.sh in the container.
set -euo pipefail
out="$1"
src=/build/src
licenses="$out/licenses"
mkdir -p "$licenses"

# take <project> <license's name> <file>...
take() {
  local at name="$1" spdx="$2" file
  at="$(echo "$src/$name"-[0-9]*)"
  echo "${at##*/}: $spdx" >> "$licenses/README.txt"
  mkdir -p "$licenses/$name"
  for file in "${@:3}"; do
    cp "$at/$file" "$licenses/$name/"
  done
}

{
  echo "libmpv.so.2 is mpv's player library, built for Postrinch with the"
  echo "libraries below inside it. It has no GPL parts."
  echo
} > "$licenses/README.txt"
take mpv "LGPL-2.1-or-later (built with -Dgpl=false)" Copyright LICENSE.LGPL
take ffmpeg "LGPL-2.1-or-later (built without --enable-gpl)" LICENSE.md COPYING.LGPLv2.1
take libplacebo LGPL-2.1-or-later LICENSE
take fribidi LGPL-2.1-or-later COPYING
take libass ISC COPYING
take harfbuzz MIT COPYING
take freetype "FTL (the FreeType License)" LICENSE.TXT docs/FTL.TXT
take fontconfig MIT COPYING
take expat MIT COPYING
take zlib Zlib LICENSE
take dav1d BSD-2-Clause COPYING
take fast_float MIT LICENSE-MIT
take Vulkan-Headers Apache-2.0 LICENSES/Apache-2.0.txt
# From the compiler, linked in: GCC's runtime library exception.
mkdir -p "$licenses/gcc"
cp /usr/share/doc/libstdc++6/copyright "$licenses/gcc/" 2> /dev/null \
  || cp /usr/share/doc/gcc-13-base/copyright "$licenses/gcc/"
cat >> "$licenses/README.txt" <<'T'
gcc (libstdc++, libgcc): GPL-3.0 with the GCC Runtime Library Exception

Source: the complete source of all of these, with the scripts that build it,
is libmpv-sources.tar, offered wherever this library is offered. To use your
own build of the library, put it in place of this one: it is an ordinary
shared library with mpv's client API.
T

# The archives as downloaded and this folder: enough to build the same file.
tar cf "$out/libmpv-sources.tar" --sort=name --owner=0 --group=0 --numeric-owner \
  --mtime="@$SOURCE_DATE_EPOCH" --mode=u=rwX,go=rX \
  --transform='s,^tools,libmpv-sources/tools/libmpv,;s,^sources,libmpv-sources/sources,' \
  -C / tools sources
