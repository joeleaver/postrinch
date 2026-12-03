# Self-hosted CI trial (shadow only)

**Question.** Does a GitHub self-hosted runner on Joe's desktop, with its
build caches kept warm between runs, make postrinch's Linux checks much
faster, without changing their results and without slowing the desktop?

**Status.** Running since 2026-12-02. Shadow only: nothing waits on it. The
shadow workflow is not a required check, merges and promotion read
`ci.yml`'s runs only, and no real check runs on the runner. Whether to move
any check onto it is decided after the trial.

**Pass bar.** Clearly faster, zero unexplained disagreements with
GitHub-hosted CI, and no noticeable slowdown of the desktop.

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
GitHub's runners. Pull requests from forks never run on this machine: every
job checks that the head repository is this one.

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
- **Isolation:** jobs get a HOME of their own (`~/actions-runner/postrinch/home`)
  and no `DISPLAY`, Wayland or session D-Bus, so tests can't touch Joe's real
  Postrinch data, config, keyring or screen. `CARGO_HOME` and `RUSTUP_HOME`
  are Joe's, and the sandbox's `~/.config/kache` links to Joe's, so the warm
  caches are shared. The jobs' PATH leaves out `~/.local/bin`, whose `cargo`
  is another project's wrapper.
- This only isolates by convention: jobs run as Joe. That is acceptable for
  same-repository PRs, which are Joe's own and Joe's agents' code, already run on
  this machine; it is why fork PRs are refused.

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
  runner's disk use. Data: `~/actions-runner/trial/data/{samples,jobs,disk}.csv`.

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
