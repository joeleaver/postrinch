#!/usr/bin/env bash
# Runner job-completed hook (ACTIONS_RUNNER_HOOK_JOB_COMPLETED): the job is over.
TRIAL="${CI_TRIAL_DIR:?set in the runner .env by install.sh}"
job="${GITHUB_RUN_ID}/${GITHUB_RUN_ATTEMPT}/${GITHUB_JOB}"
echo "$(date -Is),end,$job,$GITHUB_SHA,$GITHUB_EVENT_NAME" >>"$TRIAL/data/jobs.csv"
rm -f "$TRIAL/state/job"
