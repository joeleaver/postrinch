#!/usr/bin/env bash
# Installs the self-hosted runner for the shadow CI trial
# (docs/ci-selfhosted-trial.md) on this machine, in user space. Idempotent:
# run it again after changing anything in this folder.
#
#   tools/ci-selfhosted/install.sh
#
# Undo everything with tools/ci-selfhosted/rollback.sh.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
REPO=joeleaver/postrinch
VERSION=2.338.2
SHA256=baebf204307bac6193480852732f0aba2ae97b6c5597c244f4d5558390147c40 # from the release notes
RUNNER="$HOME/actions-runner/postrinch"
TRIAL="$HOME/actions-runner/trial"
UNITS="$HOME/.config/systemd/user"

# 0. postrinch is public. The runner's job hook refuses forks' jobs, and as a
# second line no outside contributor's run may start without approval.
policy=$(gh api "repos/$REPO/actions/permissions/fork-pr-contributor-approval" --jq .approval_policy)
if [ "$policy" != all_external_contributors ]; then
    echo "install: the fork-PR approval policy is '$policy'; it must be all_external_contributors" >&2
    exit 1
fi

# 1. The official runner, checked against the sha256 its release publishes.
if [ ! -x "$RUNNER/run.sh" ]; then
    mkdir -p "$RUNNER"
    tmp=$(mktemp -d)
    curl -fsSL -o "$tmp/runner.tgz" \
        "https://github.com/actions/runner/releases/download/v$VERSION/actions-runner-linux-x64-$VERSION.tar.gz"
    echo "$SHA256  $tmp/runner.tgz" | sha256sum -c -
    tar xzf "$tmp/runner.tgz" -C "$RUNNER"
    rm -rf "$tmp"
fi

# 2. Registered to this repository only. A local registration GitHub no
# longer has (deleted on the site or by the API) is cleared and made again:
# the runner can't start with it.
# Only a definite answer clears it: a failed lookup stops the install
# (set -e) instead of looking like a missing runner.
name="$(hostname -s)-warm"
command -v jq >/dev/null || { echo "install: needs jq" >&2; exit 1; }
if [ -f "$RUNNER/.runner" ]; then
    agent=$(jq -r '.agentName // empty' "$RUNNER/.runner")
    [ -n "$agent" ] || { echo "install: $RUNNER/.runner names no runner" >&2; exit 1; }
    registered=$(gh api "repos/$REPO/actions/runners" --paginate --jq '.runners[].name')
    if ! grep -qxF -- "$agent" <<<"$registered"; then
        rm -f -- "$RUNNER/.runner" "$RUNNER/.credentials" "$RUNNER/.credentials_rsaparams"
    fi
fi
if [ ! -f "$RUNNER/.runner" ]; then
    token=$(gh api -X POST "repos/$REPO/actions/runners/registration-token" --jq .token)
    (cd "$RUNNER" && ./config.sh --unattended --url "https://github.com/$REPO" --token "$token" \
        --name "$name" --labels warm --work _work --replace)
fi

# 3. The jobs' sandbox HOME (see the unit), sharing only kache's config.
mkdir -p "$RUNNER/home/.config" "$RUNNER/home/.run"
chmod 700 "$RUNNER/home/.run"
ln -sfn "$HOME/.config/kache" "$RUNNER/home/.config/kache"

# 4. The jobs' PATH: the machine's toolchain and kache's C/C++ shims, but not
# ~/.local/bin, whose `cargo` is another project's wrapper. The runner reads
# .path and .env when it starts.
echo "$HOME/.cargo/bin:$HOME/.local/lib/kache/shims:/usr/local/bin:/usr/bin:/bin" >"$RUNNER/.path"
cat >"$RUNNER/.env" <<ENV
LANG=C.UTF-8
CI_TRIAL_DIR=$TRIAL
CI_SANDBOX_HOME=$RUNNER/home
CI_KACHE=$HOME/.local/bin/kache
ACTIONS_RUNNER_HOOK_JOB_STARTED=$TRIAL/bin/hook-job-started.sh
ACTIONS_RUNNER_HOOK_JOB_COMPLETED=$TRIAL/bin/hook-job-completed.sh
ENV

# 5. The logger, its hooks and its probe crate.
mkdir -p "$TRIAL/bin" "$TRIAL/data" "$TRIAL/state" "$TRIAL/probe/src"
install -m 755 "$here"/logger.sh "$here"/hook-job-started.sh "$here"/hook-job-completed.sh "$TRIAL/bin/"
"$here/make-probe.sh" "$TRIAL/probe"

# 6. The units.
mkdir -p "$UNITS"
install -m 644 "$here"/units/postrinch-runner.service "$here"/units/postrinch-runner-logger.service "$UNITS/"
systemctl --user daemon-reload
systemctl --user enable postrinch-runner.service
systemctl --user restart postrinch-runner.service postrinch-runner-logger.service
systemctl --user --no-pager status postrinch-runner.service | head -5
