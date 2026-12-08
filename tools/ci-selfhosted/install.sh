#!/usr/bin/env bash
# Installs the self-hosted runners for the shadow CI trial
# (docs/ci-selfhosted-trial.md) on this machine, in user space. Idempotent:
# run it again after changing anything in this folder.
#
#   tools/ci-selfhosted/install.sh [RUNNERS]
#
# RUNNERS (default 1) runner instances, each in ~/actions-runner/postrinch-N
# with its own registration, work dir and warm build dir, run side by side in
# one shared CPU and memory budget (units/builds-postrinchci.slice). Running it
# with a smaller number stops and deregisters the instances above it.
#
# Undo everything with tools/ci-selfhosted/rollback.sh.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
REPO=joeleaver/postrinch
VERSION=2.338.2
SHA256=baebf204307bac6193480852732f0aba2ae97b6c5597c244f4d5558390147c40 # from the release notes
RUNNERS="${1:-1}"
case "$RUNNERS" in [1-9]|[1-9][0-9]) ;; *) echo "install: RUNNERS must be 1 to 99" >&2; exit 1 ;; esac
TRIAL="$HOME/actions-runner/trial"
UNITS="$HOME/.config/systemd/user"

# 0. postrinch is public. The runner's job hook refuses forks' jobs, and as a
# second line no outside contributor's run may start without approval.
policy=$(gh api "repos/$REPO/actions/permissions/fork-pr-contributor-approval" --jq .approval_policy)
if [ "$policy" != all_external_contributors ]; then
    echo "install: the fork-PR approval policy is '$policy'; it must be all_external_contributors" >&2
    exit 1
fi

command -v jq >/dev/null || { echo "install: needs jq" >&2; exit 1; }
# shellcheck source-path=SCRIPTDIR source=build-dir.sh
. "$here/build-dir.sh"
# shellcheck source-path=SCRIPTDIR source=runner-config.sh
. "$here/runner-config.sh"
# Where cargo puts the runners' build dirs, from ~/.cargo/config.toml.
BUILD_ROOT=$(cargo_build_root)
# The runners GitHub has registered for this repository, read once.
registered=$(gh api "repos/$REPO/actions/runners" --paginate --jq '.runners[].name')

# The first layout ran one runner from ~/actions-runner/postrinch, with the
# unit postrinch-runner.service. That runner is stopped and deregistered, and
# its folder becomes instance 1's (registered afresh below); its build dir is
# deleted. The trial's phase-1 data is set aside in data-phase1.
migrate_single_runner() {
    local old="$HOME/actions-runner/postrinch" new="$HOME/actions-runner/postrinch-1" token
    if [ -f "$UNITS/postrinch-runner.service" ]; then
        systemctl --user disable --now postrinch-runner.service postrinch-runner-logger.service \
            || { echo "install: could not stop the single runner" >&2; return 1; }
        rm -f -- "$UNITS/postrinch-runner.service" || return 1
    fi
    [ -d "$old" ] || return 0
    if runner_config "$old" >/dev/null; then
        token=$(gh api -X POST "repos/$REPO/actions/runners/remove-token" --jq .token) \
            || { echo "install: no remove token; $old is kept" >&2; return 1; }
        (cd "$old" && ./config.sh remove --token "$token") \
            || { echo "install: deregistering $old failed; it is kept" >&2; return 1; }
    fi
    if [ -e "$new" ]; then
        echo "install: both $old and $new exist; remove one by hand" >&2
        return 1
    fi
    # Run under `if !`, so set -e is off here: every step checks itself.
    mv -- "$old" "$new" || return 1
    # The old build dir is deleted, not moved: cargo doesn't rebuild when only
    # the path changes, so a moved one runs test binaries that look for their
    # fixtures under the old path (assert-warm-setup.sh). kache keeps the
    # rebuild cheap.
    rm -rf -- "$BUILD_ROOT$old" || return 1
    if [ -d "$TRIAL/data" ] && [ ! -e "$TRIAL/data-phase1" ]; then
        mv -- "$TRIAL/data" "$TRIAL/data-phase1" || return 1
    fi
    rm -f -- "$TRIAL/state/job" "$TRIAL/state/job-start"
}
if ! migrate_single_runner; then exit 1; fi

# Instance i: its runner, registration, sandbox HOME and environment.
install_runner() {
    local i="$1" RUNNER="$HOME/actions-runner/postrinch-$1" name agent token tmp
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
    name="$(hostname -s)-warm-$i"
    local config
    if config=$(runner_config "$RUNNER"); then
        agent=$(jq -r '.agentName // empty' "$config")
        [ -n "$agent" ] || { echo "install: $config names no runner" >&2; exit 1; }
        if ! grep -qxF -- "$agent" <<<"$registered"; then
            runner_forget "$RUNNER"
        fi
    fi
    if ! runner_config "$RUNNER" >/dev/null; then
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
CI_RUNNER_INSTANCE=$i
CI_SANDBOX_HOME=$RUNNER/home
CI_KACHE=$HOME/.local/bin/kache
ACTIONS_RUNNER_HOOK_JOB_STARTED=$TRIAL/bin/hook-job-started.sh
ACTIONS_RUNNER_HOOK_JOB_COMPLETED=$TRIAL/bin/hook-job-completed.sh
ENV
}

# An instance above RUNNERS: stopped, deregistered and deleted with its build
# dir, as rollback.sh does for all of them. A failure keeps its folder.
remove_runner() {
    local i="$1" RUNNER="$HOME/actions-runner/postrinch-$1" token
    systemctl --user disable --now "postrinch-runner@$i.service" 2>/dev/null || true
    if runner_config "$RUNNER" >/dev/null; then
        token=$(gh api -X POST "repos/$REPO/actions/runners/remove-token" --jq .token) \
            || { echo "install: no remove token; $RUNNER is kept" >&2; return 1; }
        (cd "$RUNNER" && ./config.sh remove --token "$token") \
            || { echo "install: deregistering $RUNNER failed; it is kept" >&2; return 1; }
    fi
    rm -rf -- "$RUNNER" "$BUILD_ROOT$RUNNER" "$TRIAL/state/$i"
}

for i in $(seq 1 "$RUNNERS"); do install_runner "$i"; done

# 5. The logger, its hooks and its probe crate.
mkdir -p "$TRIAL/bin" "$TRIAL/data" "$TRIAL/state" "$TRIAL/probe/src"
install -m 755 "$here"/logger.sh "$here"/hook-job-started.sh "$here"/hook-job-completed.sh "$TRIAL/bin/"
install -m 644 "$here"/build-dir.sh "$TRIAL/bin/"
"$here/make-probe.sh" "$TRIAL/probe"

# 6. The units: the slice and target, one runner unit per instance, and the
# logger. Instances above RUNNERS left from an earlier install go.
mkdir -p "$UNITS"
# The slice was postrinch-runners.slice until it moved under builds.slice.
rm -f -- "$UNITS/postrinch-runners.slice"
install -m 644 "$here"/units/builds-postrinchci.slice "$here"/units/postrinch-runners.target \
    "$here"/units/postrinch-runner@.service "$here"/units/postrinch-runner-logger.service "$UNITS/"
systemctl --user daemon-reload
for dir in "$HOME"/actions-runner/postrinch-*; do
    i="${dir##*-}"
    case "$i" in ''|*[!0-9]*) continue ;; esac
    if [ "$i" -gt "$RUNNERS" ]; then
        remove_runner "$i" || { echo "install: stopped before (re)starting the runners" >&2; exit 1; }
    fi
done
units=(postrinch-runners.target postrinch-runner-logger.service)
for i in $(seq 1 "$RUNNERS"); do units+=("postrinch-runner@$i.service"); done
systemctl --user enable "${units[@]}"
systemctl --user restart "${units[@]}"
systemctl --user --no-pager list-units 'postrinch-runner*' | head -$((RUNNERS + 3))
