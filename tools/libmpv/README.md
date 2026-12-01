# Linux's video library

Postrinch plays video with rinch-video, which loads mpv's client library. On
Linux that is the one file this folder builds, `libmpv.so.2` for x86_64, the
same on every distribution; the system's own libmpv is not used.

    tools/libmpv/build.sh            # needs docker; into target/libmpv/out

| In `out/` | |
| --- | --- |
| `libmpv.so.2` | the library |
| `licenses/` | the license of everything in it: ships with it |
| `libmpv-sources.tar` | the source offer the LGPL asks for: offered wherever the library is |
| `harness` | the test's program |

## What is inside

mpv, ffmpeg, libass, libplacebo, dav1d, fontconfig, freetype, harfbuzz,
fribidi, expat, zlib and GCC's libstdc++, all static, only mpv's client API
visible. `sources.txt` pins each archive by SHA-256.

- **LGPL only.** mpv with `-Dgpl=false`, ffmpeg without `--enable-gpl`,
  `--enable-nonfree` or `--enable-version3`.
- **Software only.** rinch-video draws with `MPV_RENDER_API_TYPE_SW`: no
  OpenGL, Vulkan, X11, Wayland or hardware decoding.
- **Files only.** ffmpeg has no network and the `file` protocol alone. No
  scripts, no youtube-dl.
- **What people post** (`ffmpeg-parts.sh`): mp4/mov, webm/mkv, avi, ogg, ts,
  flv, wmv, and the common codecs in them, AV1 through dav1d. No encoders.
- **One patch**: mpv's software renderer does not rotate, and an upright phone
  video would lie on its side (`patches/`).

## What it needs

- glibc 2.39 at most, the release's own floor. Nothing else is linked.
- Sound through `libpulse.so.0`, which PipeWire's desktops have too. It is
  loaded when a sound output is first opened (`pulse/pulse_lazy.c`); without
  it, or without a server, the video plays silently.
- The system's fonts for subtitles, through its fontconfig files if it has them
  (without, whatever is in `/usr/share/fonts`).

## Known limits

- The process must have `LC_NUMERIC` set to `C`, or `mpv_create` answers NULL.
- The options `ytdl` and `load-scripts` do not exist (there are no scripts):
  setting them fails with "option not found", which is as good as `no`.
- HDR video is converted by swscale, without mpv's tone mapping.
- JACK, ALSA and OSS are not outputs.

## Reproducible

The container is Ubuntu 24.04 by digest with packages from its archive on one
day, sources are checked, and the build has no network. Two builds of the same
folder give the same file. To update a library, change its line in
`sources.txt`.

## Tests

    tools/libmpv/test/clips.sh target/libmpv/clips
    tools/libmpv/test/matrix.sh target/libmpv/out target/libmpv/clips [distribution...]

`check.sh` (part of the build) looks at the file; `matrix.sh` runs it in
Ubuntu 24.04, Debian 13, Fedora, Arch and openSUSE Tumbleweed: each without
libpulse, with libpulse and no server, and with a server whose null sink is
recorded. Pictures are checked by pixel, sound by its frequency. CI does all
of it (`.github/workflows/libmpv.yml`) when this folder changes. The images
are unpinned on purpose. Sound through real speakers is not tested.
