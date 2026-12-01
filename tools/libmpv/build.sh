#!/usr/bin/env bash
# Builds libmpv.so.2 for Linux x86_64 (README.md). Needs docker.
# Usage: build.sh [work folder]   (default: target/libmpv)
#
# The result is <work>/out: the library, its licenses, the test harness and
# the source bundle the LGPL asks us to offer.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="${1:-$here/../../target/libmpv}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"
jobs="${JOBS:-$(nproc)}"
jobs=$((jobs > 8 ? 8 : jobs))

"$here/fetch.sh" "$work/sources"

image="postrinch-libmpv-build"
docker build -q -t "$image" - < "$here/Dockerfile" > /dev/null

rm -rf "$work/out" "$work/build"
mkdir -p "$work/out" "$work/build"
# No network: everything the build uses is in the image or was checked above.
docker run --rm --network none --user "$(id -u):$(id -g)" \
  -v "$here:/tools:ro" -v "$work/sources:/sources:ro" \
  -v "$work/build:/build" -v "$work/out:/out" \
  -e JOBS="$jobs" -e HOME=/build "$image" /tools/compile.sh
"$here/sizes.sh" "$work/out/libmpv.so.2"
