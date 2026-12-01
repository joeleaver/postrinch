# shellcheck shell=bash disable=SC2034,SC2154
# What only the Windows build does: cross-compiling with llvm-mingw
# (windows/Dockerfile). Sourced by compile.sh, which defines stage, src and
# the helpers used here; these files set what it uses.
host=x86_64-w64-mingw32
library_file=libmpv-2.dll
# Windows 10's API. The stack protector and _FORTIFY_SOURCE are what Ubuntu's
# compiler does unasked; Control Flow Guard is Windows' own.
guard="-mguard=cf -fstack-protector-strong"
target_cflags=" $guard -D_FORTIFY_SOURCE=2 -D_WIN32_WINNT=0x0A00 -DWINVER=0x0A00"
cxx_runtime=libc++.a
# iconv, a library of its own here, would only convert subtitle files in
# other code pages than UTF-8; subtitles inside the video are UTF-8.
mpv_iconv=disabled
export CC="$host-clang" CXX="$host-clang++" AR="$host-ar" RANLIB="$host-ranlib"
export CHOST="$host" # zlib's way to be told
meson_target=(--cross-file=/tools/windows/cross.ini)
ffmpeg_target=(--enable-cross-compile --arch=x86_64 --target-os=mingw32
  --cross-prefix="$host-" --enable-w32threads)
libass_target=("--host=$host" --disable-fontconfig --enable-directwrite)

# Sound goes through WASAPI and subtitles' fonts come from DirectWrite.
sound() { :; }
fonts() { :; }

link_mpv() {
  # Only WASAPI is asked for, so Direct3D, OpenGL and Vulkan stay out.
  library=shared with_meson mpv "$@" -Dwasapi=enabled \
    -Dwin32-threads=enabled \
    -Dc_link_args="$LDFLAGS -static $guard -Wl,--gc-sections -Wl,--no-insert-timestamp"
  cp "/build/mpv/$library_file" "/out/$library_file"
  "$host-strip" --strip-unneeded "/out/$library_file"
}

harness() {
  # With Control Flow Guard too: Windows checks the library's calls only in a
  # process whose program asks for it.
  # shellcheck disable=SC2046
  "$CC" -O2 -g0 -Wall -Wextra -Werror -municode -static -mguard=cf \
    -Wl,--no-insert-timestamp -I $(dir mpv)/include /tools/test/harness.c \
    -o /out/harness.exe
}
