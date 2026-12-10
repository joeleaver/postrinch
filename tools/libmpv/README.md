# The video library for Linux and Windows

Postrinch plays video with rinch-video, which loads mpv's client library at
run time, by its absolute path. This folder builds that library, one file per
system, both x86_64, from the same sources: `libmpv.so.2` for every Linux
distribution (the system's own libmpv is not used) and `libmpv-2.dll` for
Windows 10 and 11.

    tools/libmpv/build.sh              # Linux; into target/libmpv/out
    tools/libmpv/build.sh --windows    # Windows; into target/libmpv-windows/out

CI builds them with `.github/workflows/libmpv-build.yml`, which the Release
workflow calls to carry the library inside the window's program
(`crates/libmpv-bundle`; DESIGN.md, "Video"). For a local build that carries
it, set `LIBMPV_BUNDLE_DIR` to the `out/` folder.

Both need docker and nothing else, and use at most 8 jobs (`JOBS`). The
folder is a work folder of their own, given after the system; by default it
is under `target/` of the current folder. Nothing here depends on anything
outside this folder.

| In `out/` | |
| --- | --- |
| `libmpv.so.2` or `libmpv-2.dll` | the library |
| `licenses/` | the license of everything in it: ships with it |
| `libmpv-sources.tar` | the source offer the LGPL asks for: offered wherever the library is (the same for both) |
| `harness` or `harness.exe` | the test's program |

## What is inside

mpv, ffmpeg, libass, libplacebo, dav1d, freetype, harfbuzz, fribidi and zlib,
all static, only mpv's client API visible. Linux's also has fontconfig, expat
and GCC's libstdc++; Windows' has LLVM's libc++ and mingw-w64's runtime
instead. `sources.txt` pins each archive by SHA-256.

- **LGPL only.** mpv with `-Dgpl=false`, ffmpeg without `--enable-gpl`,
  `--enable-nonfree` or `--enable-version3`.
- **Software only.** rinch-video draws with `MPV_RENDER_API_TYPE_SW`: no
  OpenGL, Vulkan, Direct3D, X11, Wayland or hardware decoding.
- **Files only.** ffmpeg has no network and the `file` protocol alone. No
  scripts, no youtube-dl.
- **What people post** (`ffmpeg-parts.sh`): mp4/mov, webm/mkv, avi, ogg, ts,
  flv, wmv, and the common codecs in them, AV1 through dav1d. No encoders.
- **Patches** (`patches/`): mpv's software renderer does not rotate, and an
  upright phone video would lie on its side. On Windows, the library's
  version information says LGPL and names the DLL, not mpv's program.

## How

`compile.sh` builds everything; what only one system does is in
`compile-linux.sh` or `compile-windows.sh`, and each has its `check-*.sh`.

Windows' is cross-compiled in the same container with
[llvm-mingw](https://github.com/mstorsjo/llvm-mingw) (`windows/Dockerfile`,
by checksum): Clang, LLD and mingw-w64 for the UCRT. Not GCC's mingw-w64,
because only Clang and LLD give Control Flow Guard; not a build on a Windows
runner, because its image and MSYS2's packages change every week and could
not give the same file twice.

## What it needs

**Linux**

- glibc 2.39 at most, the release's own floor. Nothing else is linked.
- Sound through `libpulse.so.0`, which PipeWire's desktops have too. It is
  loaded when a sound output is first opened (`pulse/pulse_lazy.c`); without
  it, or without a server, the video plays silently.
- The system's fonts for subtitles, through its fontconfig files if it has them
  (without, whatever is in `/usr/share/fonts`).

**Windows**

- Windows 10 or 11. Only Windows' own DLLs are linked (the UCRT, kernel32,
  user32, gdi32, ole32, advapi32, shell32, shlwapi, avrt, bcrypt, ntdll), with
  nothing newer than Windows 10's first release; no libgcc, libc++ or
  winpthread DLL beside it. ASLR, DEP and Control Flow Guard are on.
- Load it by its absolute path; `LoadLibraryExW` with
  `LOAD_LIBRARY_SEARCH_SYSTEM32` is enough, as it needs nothing else.
- Sound through WASAPI; without a sound device the video plays silently.
- Subtitles' fonts from Windows, through DirectWrite.

## Known limits

- The process must have `LC_NUMERIC` set to `C`, or `mpv_create` answers NULL.
  On Linux GTK sets the locale; on Windows nothing does unless the process's
  own code calls `setlocale`.
- The options `ytdl` and `load-scripts` do not exist (there are no scripts):
  setting them fails with "option not found", which is as good as `no`.
- Only ever load an absolute path of a local file: mpv's own pseudo-protocols
  (`edl://`, `memory://`...) remain, and on Windows a `\\server\share` path is
  a file to Windows, read over the network.
- HDR video is converted by swscale, without mpv's tone mapping.
- On Linux, JACK, ALSA and OSS are not outputs.

## Reproducible

The container is Ubuntu 24.04 by digest with the packages `packages.txt` pins
by SHA-256, the Windows toolchain is checked by its checksum, sources are
checked, and neither the container's build nor the library's has network.
Two builds of the same folder give the same file. To update a library,
change its line in `sources.txt`.

`packages.txt` is what apt chose from Ubuntu's archive as it was on one day
(snapshot.ubuntu.com), with the SHA-256 from Ubuntu's signed index; `fetch.sh`
gets each file from Launchpad's librarian, which keeps every package Ubuntu
published. The snapshot server builds each answer on demand, often taking
20 s a file or failing with 5xx for a while, so builds don't use it: only
`packages.sh` does, when the packages or the day change:

    tools/libmpv/packages.sh 20261130T000000Z   # rewrites packages.txt

## Tests

    tools/libmpv/test/clips.sh target/libmpv/clips
    tools/libmpv/test/matrix.sh target/libmpv/out target/libmpv/clips [distribution...]
    pwsh tools/libmpv/test/run-windows.ps1 target/libmpv-windows/out target/libmpv/clips

`check-*.sh` (part of the build) looks at the file. `matrix.sh` runs Linux's
in Ubuntu 24.04, Debian 13, Fedora, Arch and openSUSE Tumbleweed: each without
libpulse, with libpulse and no server, and with a server whose null sink is
recorded. `run-windows.ps1` runs Windows' from a folder whose name is not
ASCII, also with the file open in another program and deleted while it plays.
Both check pictures by pixel, sound by its frequency (decoded to a file), and
that remote URLs and files naming others are refused. CI does all of it
(`.github/workflows/libmpv.yml`) when this folder changes, Windows' on
`windows-latest`. The Linux images are unpinned on purpose. Sound through real
speakers is not tested, nor on Windows through WASAPI at all: CI's runners
have no sound device.
