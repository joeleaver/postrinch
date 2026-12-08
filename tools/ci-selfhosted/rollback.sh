#!/usr/bin/env bash
# Ends the self-hosted CI trial (docs/ci-selfhosted-trial.md) in one command:
#
#   tools/ci-selfhosted/rollback.sh
#
# 1. stops and disables the runners' and the logger's user units and removes
#    them;
# 2. deregisters every runner instance from GitHub and deletes its folder and
#    build dir;
# 3. disables the shadow workflow on GitHub at once, and opens a pull request
#    deleting it and this folder from the repository.
# The trial's measurements in ~/actions-runner/trial/data are kept.
set -uo pipefail
REPO=joeleaver/postrinch
UNITS="$HOME/.config/systemd/user"
# shellcheck source-path=SCRIPTDIR source=build-dir.sh
. "$(dirname "$0")/build-dir.sh"
# shellcheck source-path=SCRIPTDIR source=runner-config.sh
. "$(dirname "$0")/runner-config.sh"
# Where cargo puts the runners' build dirs. Without it the rollback still
# goes on, and says which build dirs it left.
BUILD_ROOT=$(cargo_build_root) || BUILD_ROOT=""

mapfile -t instances < <(systemctl --user list-units --all --plain --no-legend 'postrinch-runner@*.service' | awk '{print $1}')
units=(postrinch-runners.target postrinch-runner-logger.service "${instances[@]}")
# The first layout's single runner, if still here.
[ -f "$UNITS/postrinch-runner.service" ] && units+=(postrinch-runner.service)
systemctl --user disable --now "${units[@]}"
# postrinch-runners.slice is the slice's name before it moved under builds.slice.
systemctl --user stop builds-postrinchci.slice postrinch-runners.slice 2>/dev/null
rm -f "$UNITS/postrinch-runners.target" "$UNITS/builds-postrinchci.slice" "$UNITS/postrinch-runners.slice" \
    "$UNITS/postrinch-runner@.service" "$UNITS/postrinch-runner-logger.service" \
    "$UNITS/postrinch-runner.service"
systemctl --user daemon-reload

# Deregister before deleting anything: without a runner's folder there is
# nothing left to deregister it with (it would stay listed on GitHub).
for RUNNER in "$HOME"/actions-runner/postrinch "$HOME"/actions-runner/postrinch-*; do
    [ -d "$RUNNER" ] || continue
    if runner_config "$RUNNER" >/dev/null; then
        token=$(gh api -X POST "repos/$REPO/actions/runners/remove-token" --jq .token) \
            || { echo "rollback: could not get a remove token; $RUNNER is kept" >&2; exit 1; }
        (cd "$RUNNER" && ./config.sh remove --token "$token") \
            || { echo "rollback: deregistering $RUNNER failed (a job still running?); run this again shortly" >&2; exit 1; }
    fi
    rm -rf -- "$RUNNER"
    if [ -n "$BUILD_ROOT" ]; then
        rm -rf -- "$BUILD_ROOT$RUNNER"
    else
        echo "rollback: build dir root unknown; delete $RUNNER's build dir under it by hand" >&2
    fi
done

gh workflow disable shadow-selfhosted.yml --repo "$REPO" || true

# The deletion PR, from a scratch worktree off the default branch.
repo_dir="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
base=$(gh repo view "$REPO" --json defaultBranchRef --jq .defaultBranchRef.name)
branch="claude/end-selfhosted-trial-$(date +%Y%m%d%H%M)"
wt=$(mktemp -d)
git -C "$repo_dir" fetch -q origin "$base"
git -C "$repo_dir" worktree add -q -b "$branch" "$wt" "origin/$base"
git -C "$wt" rm -q -r .github/workflows/shadow-selfhosted.yml tools/ci-selfhosted
git -C "$wt" commit -q -m "End the self-hosted CI trial: remove the shadow workflow and runner tools"
git -C "$wt" push -q -u origin "$branch"
gh pr create --repo "$REPO" --base "$base" --head "$branch" \
    --title "End the self-hosted CI trial" \
    --body "Removes the shadow workflow and tools/ci-selfhosted. The runner is already stopped and deregistered by tools/ci-selfhosted/rollback.sh.

🤖 Generated with [Claude Code](https://claude.com/claude-code)"
git -C "$repo_dir" worktree remove "$wt"
