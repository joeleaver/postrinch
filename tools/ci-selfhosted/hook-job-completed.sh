#!/usr/bin/env bash
# Runner job-completed hook (ACTIONS_RUNNER_HOOK_JOB_COMPLETED): the job is
# over. Records it, with kache's hits and misses for the job's own build tree
# over the job's time (kache.csv), and tells the logger this runner instance
# is idle. Each instance has its own build tree, so another instance's
# builds never count here.
set -uo pipefail
# shellcheck source-path=SCRIPTDIR source=build-dir.sh
. "$(dirname "$0")/build-dir.sh"
TRIAL="${CI_TRIAL_DIR:?set in the runner .env by install.sh}"
INSTANCE="${CI_RUNNER_INSTANCE:?set in the runner .env by install.sh}"
state="$TRIAL/state/$INSTANCE"
job="${GITHUB_RUN_ID}/${GITHUB_RUN_ATTEMPT}/${GITHUB_JOB}"
echo "$(date -Is),end,$job,$GITHUB_SHA,$GITHUB_EVENT_NAME,$INSTANCE" >>"$TRIAL/data/jobs.csv"
start=$(cat "$state/job-start" 2>/dev/null || date +%s)
since=$(( $(date +%s) - start + 60 ))
[ -s "$TRIAL/data/kache.csv" ] || echo "job,local_hits,misses,passthroughs,hit_rate_pct" >"$TRIAL/data/kache.csv"
# kache files a build under its build dir without the /target (the build-dir
# template in ~/.cargo/config.toml).
root=$(cargo_build_root) \
    && "${CI_KACHE:?}" stats --json --full --since "${since}s" --root "$root${GITHUB_WORKSPACE:?}" 2>/dev/null \
    | jq -r --arg job "$job" '(.report // .).summary // {} | [$job, .local_hits, .misses, .passthroughs, .hit_rate_pct] | @csv' \
    >>"$TRIAL/data/kache.csv" || echo "\"$job\",,,," >>"$TRIAL/data/kache.csv"
rm -f "$state/job" "$state/job-start"
