#!/usr/bin/env bash
# Runner job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED, set in the
# runner's .env by install.sh). Runs before any step of the job; when it
# exits non-zero the job fails without running anything.
#
# 1. The guard. postrinch is public, and a pull request from a fork runs the
#    fork's own copy of the workflows, so no check written in a workflow file
#    can keep a fork's code off this machine. This hook is the runner's own
#    local config, which no pull request can change. It reads the event
#    GitHub wrote for the job and refuses anything but the shadow workflow
#    of this repository, on a pull request whose head branch is in this
#    repository or a push to `develop`.
# 2. A fresh sandbox HOME, as a hosted runner starts with, keeping only the
#    link to kache's config and GreenMail's checked jar.
# 3. Tells the trial's logger which job this runner instance is running.
set -euo pipefail
TRIAL="${CI_TRIAL_DIR:?set in the runner .env by install.sh}"
SANDBOX="${CI_SANDBOX_HOME:?set in the runner .env by install.sh}"
INSTANCE="${CI_RUNNER_INSTANCE:?set in the runner .env by install.sh}"
REPO=joeleaver/postrinch
WORKFLOW=".github/workflows/shadow-selfhosted.yml"

refuse() { echo "self-hosted runner: refusing this job: $*" >&2; exit 1; }

[ "${GITHUB_REPOSITORY:-}" = "$REPO" ] || refuse "repository ${GITHUB_REPOSITORY:-?}"
case "${GITHUB_WORKFLOW_REF:-}" in
    "$REPO/$WORKFLOW@"*) ;;
    *) refuse "workflow ${GITHUB_WORKFLOW_REF:-?}" ;;
esac
event="${GITHUB_EVENT_PATH:?}"
case "${GITHUB_EVENT_NAME:-}" in
    pull_request)
        head=$(jq -r '.pull_request.head.repo.full_name // ""' "$event")
        [ "$head" = "$REPO" ] || refuse "pull request from ${head:-an unknown repository}"
        ;;
    push)
        [ "$(jq -r '.ref // ""' "$event")" = "refs/heads/develop" ] || refuse "push to $(jq -r '.ref' "$event")"
        ;;
    *) refuse "event ${GITHUB_EVENT_NAME:-?}" ;;
esac

find "$SANDBOX" -mindepth 1 -maxdepth 1 ! -name .config ! -name .cache -exec rm -rf -- {} +
find "$SANDBOX/.config" -mindepth 1 -maxdepth 1 ! -name kache -exec rm -rf -- {} + 2>/dev/null || true
find "$SANDBOX/.cache" -mindepth 1 -maxdepth 1 ! -name postrinch -exec rm -rf -- {} + 2>/dev/null || true
find "$SANDBOX/.cache/postrinch" -mindepth 1 -maxdepth 1 ! -name greenmail -exec rm -rf -- {} + 2>/dev/null || true
mkdir -p "$SANDBOX/.run" && chmod 700 "$SANDBOX/.run"

state="$TRIAL/state/$INSTANCE"
mkdir -p "$state" "$TRIAL/data"
job="${GITHUB_RUN_ID}/${GITHUB_RUN_ATTEMPT}/${GITHUB_JOB}"
date +%s >"$state/job-start"
echo "$job" >"$state/job"
echo "$(date -Is),start,$job,$GITHUB_SHA,$GITHUB_EVENT_NAME,$INSTANCE" >>"$TRIAL/data/jobs.csv"
