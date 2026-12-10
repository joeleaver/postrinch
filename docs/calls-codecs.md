# Calls' codecs

Calls send and receive video in **H.264** and **VP8**, and sound in
**Opus**, all built into Postrinch (decided 2026-12-10): nothing is
downloaded at run time, and nothing is installed beside the app. They come
with rinch-rtc's `media` and `media-vp8` features (the workspace's
`Cargo.toml`):

| Codec | Where it comes from | Linked |
|---|---|---|
| H.264 | OpenH264, built from Cisco's C source by `openh264-sys2` | statically, always |
| VP8 | libvpx, through `env-libvpx-sys` (bindings generated with libclang) | statically in CI and releases; a local build links the system's |
| Opus | libopus, built from source by `opusic-sys` | statically, always |

Building H.264 from source means Cisco's binary licence does not cover the
H.264 patents for Postrinch: their licensing is Postrinch's own concern.
Every package and every install carries the three codecs' licenses and
libvpx's patent grant (`crates/postrinch-calls/licenses/`, listed in
`crates/postrinch-update/shipped.txt`: packaged by `tools/package.sh` and
`tools/windows/package.ps1`, and written into the install by the window).

## Building

A build of `postrinch-calls` needs a C and C++ compiler, cmake, libclang,
and libvpx with its headers; nasm makes OpenH264's encoder about three times
faster and a release must have it (without it OpenH264 builds C only,
silently).

- **Linux:** `apt install libvpx-dev nasm libclang-dev`. The build links
  `libvpx.so` unless told otherwise; that is fine for working, not for
  shipping. The libclang must be LLVM 21 or older: `env-libvpx-sys` 5.1.3
  generates its bindings with bindgen 0.68, which can't read libclang 22's
  types, so every libvpx struct comes out opaque and rinch-rtc's VP8 code
  fails with "no field `g_w` on type `vpx_codec_enc_cfg`". bindgen loads
  the newest libclang installed; where that is 22 (GitHub's Ubuntu 26.04
  runners have 20, 21 and 22), `tools/codecs/libclang-linux.sh` prints a
  `LIBCLANG_PATH` naming an older one, and the codecs action sets it. With
  no libclang 21 or older installed it fails, saying so; it never falls
  back to 22. The pin is
  [joeleaver/rinch#3281](https://github.com/joeleaver/rinch/issues/3281):
  drop it, with the script, once that issue is fixed.
- **Windows:** libvpx comes from vcpkg (below).
- **macOS:** `brew install libvpx nasm pkg-config` (not shipped yet; the
  tests run there on a major tag).

## libvpx is linked statically

A program that ships must not ask the system for libvpx: most machines have
none, and the ones that do have different versions. `env-libvpx-sys` links
it statically given `VPX_LIB_DIR` (a folder with the static library),
`VPX_INCLUDE_DIR`, `VPX_VERSION` and `VPX_STATIC=1`. Two scripts stage the
library and print that environment:

- `tools/codecs/libvpx-linux.sh <out>`: the system's `libvpx.a` from
  libvpx-dev (position-independent, as Debian and Ubuntu build it). Releases
  are built on Ubuntu 24.04, so they carry its libvpx (1.14).
- `tools/codecs/libvpx-windows.ps1 -Out <dir>`: libvpx built by vcpkg at
  the commit `tools/codecs/vcpkg.pin` names (libvpx 1.16.0), triplet
  `x64-windows-static-md`: a static library on the DLL C runtime, as Rust
  links. vcpkg fetches nasm, make and perl for its build.

CI and releases use them through one action, `.github/actions/codecs`,
which also installs nasm, and caches Windows' libvpx on the pin and the
script. On Windows it installs NASM 3.01, not the newest: NASM 3.02's
CodeView output, which a build with debug info asks for, is broken for a
file with a `.rodata` section, as eleven of OpenH264's are. The objects come
out empty or corrupt with no error, and the link then misses their
functions (`unresolved external symbol WelsDecoderI16x16LumaPredPlane_sse2`
and 134 more). The bug is
[netwide-assembler/nasm#267](https://github.com/netwide-assembler/nasm/issues/267),
fixed by its pull request #292 but in no release yet; move the pin to the
first release that has the fix. Building by hand on Windows, use NASM 3.01
too. To link statically by hand on Linux:

```bash
set -a; . <(tools/codecs/libvpx-linux.sh target/libvpx); set +a
cargo build --release -p postrinch
```

Any job that builds `postrinch-calls`, or the window, which links it,
uses the action first.

## What checks it

Between two rinch-rtc peers VP8 is always chosen (rinch-rtc offers it
first), so the calls tests' video runs twice: in the `calls` test program
with VP8, and in `calls_h264`, the same video tests with every peer
offering H.264 alone (`rinch_rtc::testing::h264_only`, process-wide, hence
a program of its own). Each test checks the codec its camera was sent in
(`rinch_rtc::testing::sending_codecs`), so a test that negotiated the
other codec fails, and one whose codec can't encode or decode sees no
frames and fails too.

| Tier | Check |
|---|---|
| Per PR | `test`: the calls tests, video among them (`tests/calls/video.rs`: a drawn camera decoded on the far side in `mesh` and at the forwarding unit in `sfu`), in VP8 (`calls`) and H.264 (`calls_h264`), with libvpx linked statically |
| Per landing | `codecs (ubuntu-24.04)`: both calls test programs ask the system for no codec library and carry libvpx's VP8 encoder and OpenH264 (`tools/codecs/check-linux.sh --calls`), and their video tests pass in a bare `ubuntu:24.04` container with no libvpx, OpenH264 or Opus (`tools/codecs/clean-machine.sh`) |
| Per release | `codecs (windows-latest)`: the same programs import no codec DLL and carry both codecs (`tools/codecs/check-windows.ps1 -calls`), and their video tests pass on the runner, which has none. `release.yml` checks the three shipped programs' imports the same way on both systems, and that the window (`postrinch`, `postrinch.exe`), which links calls, carries both codecs (`--calls`/`-calls`), and the Linux install and the Windows Setup and zip installs carry the codec licenses |

Each check also requires the C library (`libc.so.6`, `KERNEL32.dll`) among
what a program asks for, so a program it could not read fails rather than
passing on an empty list. Of the shipped programs only the window links
calls (through `postrinch-calls`), so `release.yml` names only it after
`--calls`/`-calls`: the window a person installs carries both codecs, not
just the test programs. `postrinch-mcp` and `postrinch-cli` are checked for
their imports alone.

Only a release run builds the shipped programs with the action and checks
their imports and packages: `gh workflow run release.yml --ref <branch>`
builds and checks the packages without publishing them.
