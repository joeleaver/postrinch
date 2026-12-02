#!/usr/bin/env bash
# The licenses of what is inside the library and the source bundle the LGPL
# asks for, both into a folder. Run by compile.sh in the container.
set -euo pipefail
out="$1"
src=/build/src
licenses="$out/licenses"
mkdir -p "$licenses"
case "$TARGET" in
  linux) library=libmpv.so.2 ;;
  windows) library=libmpv-2.dll ;;
esac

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
  echo "$library is mpv's player library, built with the"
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
if [[ "$TARGET" == linux ]]; then
  take fontconfig MIT COPYING
  take expat MIT COPYING
fi
take zlib Zlib LICENSE
take dav1d BSD-2-Clause COPYING
take fast_float MIT LICENSE-MIT
take Vulkan-Headers Apache-2.0 LICENSES/Apache-2.0.txt
# From the compiler, linked in.
if [[ "$TARGET" == linux ]]; then
  mkdir -p "$licenses/gcc"
  cp /usr/share/doc/libstdc++6/copyright "$licenses/gcc/" 2> /dev/null \
    || cp /usr/share/doc/gcc-13-base/copyright "$licenses/gcc/"
  echo "gcc (libstdc++, libgcc): GPL-3.0 with the GCC Runtime Library Exception" \
    >> "$licenses/README.txt"
else
  mkdir -p "$licenses/llvm" "$licenses/mingw-w64"
  cp /opt/llvm-mingw/LICENSE.TXT "$licenses/llvm/"
  cp /opt/llvm-mingw/x86_64-w64-mingw32/share/mingw32/COPYING* "$licenses/mingw-w64/"
  {
    echo "llvm (libc++, libc++abi, libunwind, compiler-rt): Apache-2.0 WITH LLVM-exception"
    echo "mingw-w64 (its runtime and winpthreads): ZPL-2.1, MIT and others, see its folder"
  } >> "$licenses/README.txt"
fi
cat >> "$licenses/README.txt" <<'T'

Source: the complete source of everything above but the compiler's runtime,
with the scripts that build it, is libmpv-sources.tar, offered wherever this
library is offered. The compiler's runtime is published by its own project. To use your
own build of the library, put it in place of this one: it is an ordinary
shared library with mpv's client API.
T

# The archives as downloaded and this folder: enough to build the same file.
tar cf "$out/libmpv-sources.tar" --sort=name --owner=0 --group=0 --numeric-owner \
  --mtime="@$SOURCE_DATE_EPOCH" --mode=u=rwX,go=rX \
  --transform='s,^tools,libmpv-sources/tools/libmpv,;s,^sources,libmpv-sources/sources,' \
  -C / tools sources
