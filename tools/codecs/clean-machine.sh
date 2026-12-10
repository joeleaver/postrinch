#!/usr/bin/env bash
# Runs a call's video end to end (the calls tests' `video::`, both codecs
# encoding and decoding a drawn camera) from a test program built with
# libvpx static (libvpx-linux.sh), in a container of <image> that has no
# libvpx and no OpenH264: only what the program asks of every Linux
# (glibc, the C++ runtime, ALSA's library). Needs docker. Debian or Ubuntu
# images; the program must be built against a glibc no newer than the
# image's.
#
# Usage: tools/codecs/clean-machine.sh <image> <calls test program>
set -euo pipefail
image="$1"
program="$(realpath "$2")"
here="$(cd "$(dirname "$0")" && pwd)"
fail() { echo "clean-machine.sh: $*" >&2; exit 1; }

"$here/check-linux.sh" "$program"

tag="postrinch-codecs-test:$(tr -c 'a-z0-9.\n' '-' <<< "$image")"
docker pull -q "$image" > /dev/null
# The ALSA library under either name (Ubuntu 24.04 renamed it), nothing
# else; and the image is checked to have no codec library at all.
docker build -q -t "$tag" - > /dev/null <<DOCKERFILE
FROM $image
RUN apt-get update -qq \
 && (apt-get install -y -qq --no-install-recommends libasound2t64 || apt-get install -y -qq --no-install-recommends libasound2) \
 && rm -rf /var/lib/apt/lists/*
RUN mkdir -p -m 1777 /home/t
DOCKERFILE

# The default network: the peers talk over loopback, but rinch-rtc gathers
# no candidate in a container with no network at all.
docker run --rm --user 1000:1000 -e HOME=/home/t \
  -v "$program:/t/calls:ro" "$tag" sh -ec '
    . /etc/os-release; echo "$PRETTY_NAME, $(ldd --version | head -1)"
    if ldconfig -p | grep -E "libvpx|libopenh264|libopus"; then
      echo "the image has a codec library: not a clean machine" >&2; exit 1
    fi
    /t/calls --test-threads 1 video:: 2>&1 | tee /tmp/run
    grep -qE "^test result: ok\. [1-9][0-9]* passed" /tmp/run \
      || { echo "no video test ran" >&2; exit 1; }
  ' || fail "video did not run in $image"
echo "clean-machine.sh: video ran in $image with no codec library installed"
