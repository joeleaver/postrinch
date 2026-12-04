#!/usr/bin/env bash
# Samples the machine for the self-hosted CI trial (docs/ci-selfhosted-trial.md).
# Run by postrinch-runner-logger.service, which starts and stops with the
# runners (postrinch-runners.target).
#
# Every 10 s, one line of samples.csv:
#   time, load1/5/15, the runners' combined CPU (µs) and memory (bytes) from
#   their shared slice, the jobs running (from the runners' job hooks,
#   `instance:job` joined by `;`, empty when all are idle), and, on every 12th
#   line (2 min), how long the probe `cargo check` took.
# Every hour, one line of disk.csv: all the runners' work dirs and build dirs.
#
# The probe runs at this unit's normal priority, outside the runner's cgroup,
# so it stands in for Joe's own sessions: a fixed crate, its source touched,
# checked without kache or incremental, so every run does the same work.
set -u
TRIAL="$HOME/actions-runner/trial"
DATA="$TRIAL/data"
RUNNERS="$HOME/actions-runner"
mkdir -p "$DATA"
[ -s "$DATA/samples.csv" ] || echo "time,load1,load5,load15,runner_cpu_usec,runner_mem_bytes,jobs,probe_s" >"$DATA/samples.csv"
[ -s "$DATA/disk.csv" ] || echo "time,work_bytes,build_bytes,data2_used_bytes" >"$DATA/disk.csv"

probe() {
    touch "$TRIAL/probe/src/lib.rs"
    local t0 t1
    t0=$(date +%s.%N)
    if RUSTC_WRAPPER='' CARGO_INCREMENTAL=0 nice -n 0 "$HOME/.cargo/bin/cargo" check --offline -q \
        --manifest-path "$TRIAL/probe/Cargo.toml" >/dev/null 2>&1; then
        t1=$(date +%s.%N)
        awk -v a="$t0" -v b="$t1" 'BEGIN { printf "%.2f\n", b - a }'
    else
        echo "fail"
    fi
}

disk() {
    local work build used
    work=$(nice -n 19 ionice -c3 du -scb "$RUNNERS"/postrinch-*/_work 2>/dev/null | tail -1 | cut -f1)
    build=$(nice -n 19 ionice -c3 du -scb "/mnt/data2/cargo-build$RUNNERS"/postrinch-* 2>/dev/null | tail -1 | cut -f1)
    used=$(df -B1 --output=used /mnt/data2 | tail -1 | tr -d ' ')
    echo "$(date -Is),${work:-0},${build:-0},$used" >>"$DATA/disk.csv"
}

n=0
while true; do
    cg=$(systemctl --user show -p ControlGroup --value postrinch-runners.slice)
    cpu=$(awk '/^usage_usec/ {print $2}' "/sys/fs/cgroup$cg/cpu.stat" 2>/dev/null)
    mem=$(cat "/sys/fs/cgroup$cg/memory.current" 2>/dev/null)
    job=""
    for f in "$TRIAL"/state/*/job; do
        [ -f "$f" ] || continue
        i="${f%/job}"; i="${i##*/}"
        job="${job:+$job;}$i:$(cat "$f" 2>/dev/null)"
    done
    read -r l1 l5 l15 _ </proc/loadavg
    p=""
    if [ $((n % 12)) -eq 0 ]; then p=$(probe); fi
    echo "$(date -Is),$l1,$l5,$l15,${cpu:-},${mem:-},${job:-},$p" >>"$DATA/samples.csv"
    if [ $((n % 360)) -eq 0 ]; then disk; fi
    n=$((n + 1))
    sleep 10
done
