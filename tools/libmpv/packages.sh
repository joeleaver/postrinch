#!/usr/bin/env bash
# Writes packages.txt: the Ubuntu packages the build's container installs,
# each pinned by SHA-256, as Ubuntu's archive had them on one day.
# Usage: packages.sh <snapshot, like 20261130T000000Z>
# Needs docker. Run it by hand, to change the container's tools or the day;
# builds only read packages.txt (README.md, "Reproducible").
#
# apt resolves the packages and their dependencies in the container's base
# image, against snapshot.ubuntu.com of that day, whose index Ubuntu signs.
# Each file is then fetched from Launchpad's librarian, which keeps every
# package Ubuntu ever published, by name: a static store, where the snapshot
# server builds each answer on demand, often taking 20 s or failing with 5xx.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
snapshot="${1:?usage: packages.sh <snapshot, like 20261130T000000Z>}"
[[ "$snapshot" =~ ^[0-9]{8}T[0-9]{6}Z$ ]] || { echo "not a snapshot: $snapshot" >&2; exit 1; }
base="$(sed -n 's/^FROM //p' "$here/Dockerfile")"
# What compile.sh runs. Recommends are left out, as in the image.
wanted=(gcc g++ make patch nasm ninja-build pkgconf gperf python3 python3-jinja2
  libpulse-dev xz-utils zstd)

lines="$(docker run --rm -i -e SNAPSHOT="$snapshot" "$base" bash -euo pipefail -s "${wanted[@]}" <<'EOF'
# apt needs certificates to reach the snapshot server, and they come from
# today's archive. Anything installing them pulls in that a wanted package needs
# (such as libssl3t64, which python3.12-minimal needs) counts as installed
# and is left out of the list. The --network none build then fails loudly on
# it rather than fetching it, so check a regenerated list with a build.
printf '%s\n' 'Acquire::Retries "10";' 'Acquire::http::Timeout "120";' \
  'Acquire::https::Timeout "120";' > /etc/apt/apt.conf.d/80retries
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates > /dev/null
apt-get update -qq --snapshot "$SNAPSHOT"
apt-get install -s -qq --no-install-recommends --snapshot "$SNAPSHOT" "$@" \
  | sed -n 's/^Inst \([^ ]*\) .*(\([^ ]*\) .*/\1=\2/p' \
  | while read -r package; do
      apt-cache show --no-all-versions --snapshot "$SNAPSHOT" "$package" \
        | awk '/^Filename:/ { file = $2 } /^SHA256:/ { sum = $2 }
               END { n = split(file, part, "/"); print sum, part[n] }'
    done
EOF
)"
[[ -n "$lines" ]] || { echo "apt resolved nothing" >&2; exit 1; }

{
  echo "# Written by packages.sh $snapshot: the build container's packages, by"
  echo "# SHA-256 from Ubuntu's signed index, from Launchpad's librarian."
  sort -k2 <<< "$lines" | while read -r sum file; do
    echo "$sum https://launchpad.net/ubuntu/+archive/primary/+files/$file"
  done
} > "$here/packages.txt"
echo "packages.txt: $(wc -l <<< "$lines") packages"
