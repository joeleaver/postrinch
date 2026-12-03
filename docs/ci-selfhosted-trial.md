# Self-hosted CI trial (shadow only)

**Question.** Does a GitHub self-hosted runner on Joe's desktop, with its
build caches kept warm between runs, make postrinch's Linux checks much
faster, without changing their results and without slowing the desktop?

**Status.** Set up on 2026-12-02; the runner is offline until Joe decides
on the fork guard (see "Forks" below). Shadow only: nothing waits on it. The
shadow workflow is not a required check, merges and promotion read
`ci.yml`'s runs only, and no real check runs on the runner. Whether to move
any check onto it is decided after the trial.

**Pass bar.** Clearly faster, zero unexplained disagreements with
GitHub-hosted CI, and no noticeable slowdown of the desktop. And every timed
run built through kache and mold into the shared build dir (each job asserts
it first, see below), with a real kache hit rate on warm runs: without them
the runner isn't worth having.

## What runs

`.github/workflows/shadow-selfhosted.yml` repeats `ci.yml`'s Linux jobs of
the per-PR and per-landing tiers (`docs/merging.md`), under the same
conditions, on `runs-on: [self-hosted, linux, x64, warm]`:

| Shadow job | Mirrors (ci.yml) | Runs on |
|---|---|---|
| `test (self-hosted)` | `test (ubuntu-latest)`: fmt, clippy, `cargo test --workspace` | every PR, every push to `develop` |
| `greenmail smoke test (self-hosted)` | `greenmail smoke test` | push to `develop`, PR into `main` |
| `video (self-hosted)` | `libmpv / linux` + `video (ubuntu-latest)` | push to `develop`, PR into `main` |

Release-tier runs (pushes to `main`, tags, nightly, Windows, macOS) stay on
GitHub's runners.

Each shadow job starts with `tools/ci-selfhosted/assert-warm-setup.sh`, which
fails the job unless cargo really builds with the machine's setup: no
environment variable overrides `~/.cargo/config.toml`, rustc runs behind
`rustc-threads` → kache and kache records the compile, the binary is linked
by mold, and the build dir is the shared one on `/mnt/data2`.

Deliberate differences from `ci.yml`, each a possible cause of disagreement:

- **Toolchain and system libraries** are the machine's (rustup `stable`,
  Kubuntu's GTK and libxdo), not a fresh `dtolnay/rust-toolchain` and
  `apt-get`. Each job prints the versions it used.
- **No `rust-cache`.** The build dir persists on the machine.
- **Cargo config** is the machine's `~/.cargo/config.toml`: mold, compressed
  debug info, `build-dir` on `/mnt/data2/cargo-build`, and the kache compiler
  cache shared with every other checkout (behind `rustc-threads`).
- **The video library and clips** are restored from the cache `ci.yml` saves
  and never saved from here. On a miss (a change under `tools/libmpv`) the
  shadow builds them itself, with Docker, which runs outside the runner's
  priority limits.
- **GreenMail's jar** stays in the runner's own cache folder instead of
  `actions/cache`; the script still checks it against `tools/greenmail.pin`.
- **One job at a time.** GitHub runs a run's jobs side by side; the one
  runner runs them in turn, and a run waits behind earlier shadow runs. Wall
  times include that wait, as they would if the runner did the real checks.

## The runner

Installed by `tools/ci-selfhosted/install.sh` (idempotent), in user space:

- `actions/runner` v2.338.2 from its GitHub release, sha256 checked against
  the release notes, in `~/actions-runner/postrinch`, registered to
  `joeleaver/postrinch` only, labels `self-hosted, Linux, X64, warm`.
- Systemd **user** unit `postrinch-runner.service`
  (`tools/ci-selfhosted/units/`). One runner, so one job at a time.
- **Priority:** `Nice=10`, `CPUWeight=20` (default 100), `IOSchedulingClass=idle`,
  `CPUQuota=1200%` (12 of 24 cores), `MemoryHigh=20G`, `MemoryMax=28G`,
  `CARGO_BUILD_JOBS=12`.
- **Isolation:** jobs get a HOME of their own (`~/actions-runner/postrinch/home`),
  emptied before every job as a hosted runner's is (keeping only the link to
  kache's config and GreenMail's checked jar), and no `DISPLAY`, Wayland or
  session D-Bus, so tests can't touch Joe's real Postrinch data, config,
  keyring or screen. `CARGO_HOME` and `RUSTUP_HOME`
  are Joe's, and the sandbox's `~/.config/kache` links to Joe's, so the warm
  caches are shared. The jobs' PATH leaves out `~/.local/bin`, whose `cargo`
  is another project's wrapper.
- That isolation only keeps honest tests apart; it is no security boundary.
  Jobs run as Joe, and they share the kache store that Joe's own builds link
  from.

### Forks: the security model

postrinch is public, and a pull request from a fork runs **the fork's own
copy** of the workflows. So nothing written in a workflow file (such as the
shadow's `head.repo` condition, which only stops fork jobs from queueing) can
keep a fork's code off this machine. Code from a fork running here could
read anything Joe can, or poison the shared kache. Two guards, both outside
any pull request's reach:

1. **The runner's job-started hook** (`tools/ci-selfhosted/hook-job-started.sh`,
   installed as the runner's local config) reads the event GitHub wrote for
   the job before any step runs, and fails the job unless it is
   `shadow-selfhosted.yml` of `joeleaver/postrinch` on a pull request whose
   head is in this repository, or on a push to `develop`.
2. **Approval for every outside contributor:** the repository's fork-PR
   approval policy must be `all_external_contributors`; `install.sh`
   refuses to install otherwise. Whoever approves a fork's run must read its
   workflow changes first.

What is left is the risk of a compromised collaborator account, which could
push a branch to this repository and have it run here.

## Measuring

- **Times and agreement:** `tools/ci-selfhosted/compare.py --out pairs.jsonl`
  pairs each shadow run with `ci.yml`'s run on the same commit and event:
  wall time of the Linux jobs (from the run's creation, so queueing counts),
  each job's time, and each check's conclusion on both sides.
- **Machine impact:** `postrinch-runner-logger.service` starts and stops with
  the runner. Every 10 s it logs load average, the runner's CPU and memory and
  which job is running (from the runner's job hooks); every 2 minutes it
  times a fixed `cargo check` probe at normal priority, outside the runner's
  cgroup, standing in for Joe's other sessions; every hour it logs the
  runner's disk use. The job-completed hook records kache's hits and misses
  for the job's build tree. Data:
  `~/actions-runner/trial/data/{samples,jobs,kache,disk}.csv`.
- **Tables:** `tools/ci-selfhosted/summarize.py pairs.jsonl` prints the
  tables for the results below. Timing counts only runs whose warm-setup check
  passed and that didn't build the video library on a cache miss.

## Results

Collecting: the aim is at least 15 paired runs over several days of real
pull requests. This section is filled in when the trial ends.

## Rollback

One command, from a checkout of this repository:

```bash
tools/ci-selfhosted/rollback.sh
```

It stops and disables the runner and logger units and removes them,
deregisters the runner and deletes its folder and build dir, disables the
shadow workflow on GitHub at once, and opens a pull request deleting the
workflow and `tools/ci-selfhosted`. The measurements in
`~/actions-runner/trial/data` are kept.
