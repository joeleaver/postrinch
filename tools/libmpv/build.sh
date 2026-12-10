#!/usr/bin/env bash
# Builds libmpv.so.2 for Linux or libmpv-2.dll for Windows, x86_64 (README.md).
# Needs docker.
# Usage: build.sh [--windows] [work folder]
#        (default: target/libmpv or target/libmpv-windows, in the current folder)
#
# The result is <work>/out: the library, its licenses, the test harness and
# the source bundle the LGPL asks us to offer.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
target=linux
default="$PWD/target/libmpv"
library=libmpv.so.2
if [[ "${1:-}" == --windows ]]; then
  shift
  target=windows
  default+=-windows
  library=libmpv-2.dll
fi
work="${1:-$default}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"
jobs="${JOBS:-$(nproc)}"
jobs=$((jobs > 8 ? 8 : jobs))

"$here/fetch.sh" "$here/sources.txt" "$work/sources"
"$here/fetch.sh" "$here/packages.txt" "$work/packages"

# Quiet, but a failed step's output is shown, not only its exit code.
image_build() {
  local log
  log="$(mktemp)"
  if ! docker build --progress=plain "$@" > "$log" 2>&1; then
    cat "$log" >&2
    rm -f "$log"
    return 1
  fi
  rm -f "$log"
}

image="libmpv-build"
# No network: the packages are the checked ones in the context.
image_build --network none -t "$image" -f "$here/Dockerfile" "$work/packages"
if [[ "$target" == windows ]]; then
  image+="-windows"
  image_build -t "$image" - < "$here/windows/Dockerfile"
fi

rm -rf "$work/out" "$work/build"
mkdir -p "$work/out" "$work/build"
# No network: everything the build uses is in the image or was checked above.
docker run --rm --network none --user "$(id -u):$(id -g)" \
  -v "$here:/tools:ro" -v "$work/sources:/sources:ro" \
  -v "$work/build:/build" -v "$work/out:/out" \
  -e TARGET="$target" -e JOBS="$jobs" -e HOME=/build "$image" /tools/compile.sh
"$here/sizes.sh" "$work/out/$library"
