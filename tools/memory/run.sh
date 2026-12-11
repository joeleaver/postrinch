#!/bin/bash
# One measured run of a Postrinch window on a copy of a store
# (docs/memory.md "Measuring"):
#
#   tools/memory/run.sh OUT BIN DATA_HOME [PLAN]
#
# BIN is a release build with the `debug` feature; DATA_HOME holds the copy
# (DATA_HOME/postrinch), which the run uses in place. The window runs in
# rinch's isolated session (headless KWin, its own D-Bus, no secret service:
# sync stays off and nothing reaches the desktop) at 2560x1440. PLAN defaults
# to two minutes settling, ten mails opened, a minute settling (drive.py).
# Samples and reports land in OUT, which is emptied first.
set -eu
[ $# -ge 3 ] || { sed -n '2,13p' "$0"; exit 2; }
out=$1 bin=$2 data=$3
plan=${4:-settle120,report:settled,open10,report:open10,settle60,report:after}
here=$(cd "$(dirname "$0")" && pwd)
[ -d "$data/postrinch/db" ] || { echo "no store copy in $data/postrinch" >&2; exit 2; }
rm -f "$data/postrinch/db/LOCK"
# rinch's own script, from the rinch this workspace builds with.
rinch=$(cd "$here/../.." && cargo metadata --format-version 1 |
    python3 -c 'import json,sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"]=="rinch"))')
isolated=$(dirname "$rinch")/../../scripts/isolated-session.sh
[ -x "$isolated" ] || isolated=$(dirname "$rinch")/../scripts/isolated-session.sh
rm -rf "$out"
mkdir -p "$out"
"$isolated" --kwin --width 2560 --height 1440 -- \
    python3 -I "$here/drive.py" "$(realpath "$bin")" "$(realpath "$out")" "$(realpath "$data")" "$plan"
