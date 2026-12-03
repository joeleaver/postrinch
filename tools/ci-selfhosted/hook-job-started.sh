#!/usr/bin/env bash
# Runner job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED, set in the
# runner's .env by install.sh): tells the trial's logger which job is running.
TRIAL="${CI_TRIAL_DIR:?set in the runner .env by install.sh}"
mkdir -p "$TRIAL/state" "$TRIAL/data"
job="${GITHUB_RUN_ID}/${GITHUB_RUN_ATTEMPT}/${GITHUB_JOB}"
echo "$job" >"$TRIAL/state/job"
echo "$(date -Is),start,$job,$GITHUB_SHA,$GITHUB_EVENT_NAME" >>"$TRIAL/data/jobs.csv"
