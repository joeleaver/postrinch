#!/usr/bin/env bash
# Tests the built library in one distribution, or all of them, with and
# without PulseAudio's library. Needs docker.
# Usage: matrix.sh <build.sh's out folder> <clips folder> [distribution...]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(cd "$1" && pwd)"
clips="$(cd "$2" && pwd)"
shift 2

# Not pinned: these are what people run today, the rolling ones above all.
image_of() {
  case "$1" in
    ubuntu) echo ubuntu:24.04 ;;
    debian) echo debian:13 ;;
    fedora) echo fedora:latest ;;
    arch) echo archlinux:latest ;;
    opensuse) echo opensuse/tumbleweed:latest ;;
    *) echo "unknown distribution $1" >&2; return 1 ;;
  esac
}

# A font for the subtitles in every case; then libpulse, or also a server.
# GTK itself brings no libpulse.
install_of() {
  local apt="apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends"
  case "$1/$2" in
    ubuntu/none | debian/none) echo "$apt fonts-dejavu-core" ;;
    ubuntu/no-server | debian/no-server) echo "$apt fonts-dejavu-core libpulse0" ;;
    ubuntu/pulse | debian/pulse) echo "$apt fonts-dejavu-core pulseaudio pulseaudio-utils libgtk-3-0t64" ;;
    fedora/none) echo "dnf install -y -q dejavu-sans-fonts findutils" ;;
    fedora/no-server) echo "dnf install -y -q dejavu-sans-fonts findutils pulseaudio-libs" ;;
    fedora/pulse) echo "dnf install -y -q --allowerasing dejavu-sans-fonts findutils pulseaudio pulseaudio-utils gtk3" ;;
    arch/none) echo "pacman -Syu --noconfirm --noprogressbar ttf-dejavu" ;;
    arch/no-server) echo "pacman -Syu --noconfirm --noprogressbar ttf-dejavu libpulse" ;;
    arch/pulse) echo "pacman -Syu --noconfirm --noprogressbar ttf-dejavu pulseaudio libpulse gtk3" ;;
    opensuse/none) echo "zypper -q -n install --no-recommends dejavu-fonts findutils" ;;
    opensuse/no-server) echo "zypper -q -n install --no-recommends dejavu-fonts findutils libpulse0" ;;
    opensuse/pulse) echo "zypper -q -n install --no-recommends dejavu-fonts findutils pulseaudio pulseaudio-utils libgtk-3-0" ;;
  esac
}

failed=()
[[ $# -gt 0 ]] || set -- ubuntu debian fedora arch opensuse
for distro in "$@"; do
  base="$(image_of "$distro")"
  docker pull -q "$base" > /dev/null
  for sound in none no-server pulse; do
    echo "=== $distro, $sound"
    image="postrinch-libmpv-test:$distro-$sound"
    # --no-cache: a rolling distribution is tested as it is now.
    if ! docker build -q --no-cache -t "$image" - > /tmp/libmpv-image.$$ 2>&1 <<EOF
FROM $base
RUN $(install_of "$distro" "$sound")
RUN mkdir -p -m 1777 /home/t
EOF
    then
      tail -20 /tmp/libmpv-image.$$
      failed+=("$distro/$sound (its packages)")
      continue
    fi
    docker run --rm --network none --user 1000:1000 -e HOME=/home/t \
      -v "$out:/t/lib:ro" -v "$out/harness:/t/harness:ro" \
      -v "$clips:/t/clips:ro" -v "$here/run.sh:/t/run.sh:ro" \
      "$image" sh -c '. /etc/os-release; echo "$PRETTY_NAME $(ldd --version 2>&1 | head -1)"; sh /t/run.sh '"$sound" \
      || failed+=("$distro/$sound")
  done
done
rm -f /tmp/libmpv-image.$$

if ((${#failed[@]})); then
  printf 'FAILED: %s\n' "${failed[@]}" >&2
  exit 1
fi
echo "all passed"
