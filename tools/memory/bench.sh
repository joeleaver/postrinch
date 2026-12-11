#!/bin/bash
# Search and sidebar-count times on a store copy, with the CLI's peak RSS:
# for checking that a memory change doesn't make listing or search slower.
#
#   tools/memory/bench.sh POSTRINCH_CLI DATA_HOME
#
# Each query runs three times; the median CPU time (user + system) and the
# highest peak RSS are shown. CPU time, not wall-clock: on a loaded machine
# the wall clock of one query swings several-fold. Compare builds in the
# same sitting.
set -eu
[ $# -eq 2 ] || { sed -n '2,9p' "$0"; exit 2; }
cli=$1
export XDG_DATA_HOME=$2
XDG_CONFIG_HOME=$(mktemp -d)
export XDG_CONFIG_HOME
trap 'rm -rf "$XDG_CONFIG_HOME"' EXIT
rm -f "$XDG_DATA_HOME/postrinch/db/LOCK"
three() {
    for _ in 1 2 3; do
        /usr/bin/time -f "%U %S %M" "$@" 2>&1 >/dev/null | tail -1
    done | awk '{print $1 + $2, $3}' | sort -n |
        awk -v q="$label" '{t[NR]=$1; if ($2>m) m=$2} END {printf "%-28s %6.2f s CPU  %5.0f MB\n", q, t[2], m/1024}'
}
for q in "in:inbox" "is:unread" "invoice" "from:amazon" "newer_than:2d" "in:inbox newer_than:30d"; do
    label="search $q" three "$cli" search "$q" --limit 50
done
label="views (sidebar counts)" three "$cli" views
