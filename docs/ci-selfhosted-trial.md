# Self-hosted CI trial (shadow only)

**Question.** Does a GitHub self-hosted runner on one of Joe's own
machines, with its build caches kept warm between runs, make postrinch's
Linux checks much faster, without changing their results and without
slowing what the machine is for? The runners ran on joe-laptop, then on
beastie (Joe's desktop), and since phase 5 on joe-laptop again, which is
now a TV media and gaming PC: there "no noticeable slowdown" means the
couch session and its games.

**Status.** Running, shadow only: nothing waits on it. The shadow workflow
is not a required check, merges and promotion read `ci.yml`'s runs only, and
no real check runs on the runners. Whether to move any check onto them is
decided after the trial. Five phases (see "Results"), each kept apart:

1. **One runner** on joe-laptop (2026-12-02 to 2026-12-04 01:06 UTC), 12
   cores at most. Data: `~/actions-runner/trial/data-phase1`.
2. **Three runners** on joe-laptop, sharing 16 cores (2026-12-04 01:06 UTC
   to 2026-12-08 19:14 UTC; `compare.py --since 2026-12-04T01:06:00Z
   --until 2026-12-08T19:14:00Z`). Data: `data-phase2-laptop`, as copied to
   beastie; the laptop's later samples stayed on the laptop.
3. **Three runners on beastie**, the new main workstation, sharing 16 threads
   (2026-12-08 19:18 UTC to 22:21 UTC; `compare.py --since
   2026-12-08T19:18:00Z --until 2026-12-08T22:21:02Z`). Data: `data`, up to
   22:21.
4. **One runner on beastie**, 8 threads (2026-12-08 22:21 UTC to
   2026-12-14 22:40 UTC; `compare.py --since 2026-12-08T22:21:12Z --until
   2026-12-14T22:40:00Z`, and the same for `summarize.py`). Data: beastie's
   `data`, from 22:21. From 2026-12-09 15:50 UTC every job failed the warm
   check (see "Phase 4").
5. **Three runners on joe-laptop again**, now a build machine for beastie
   beside its new job as a TV media and gaming PC, sharing 16 threads below
   the couch session (from 2026-12-14 22:45 UTC; `compare.py --since
   2026-12-14T22:45:00Z`). Data: joe-laptop's `data`, from 22:45.

Runs that failed for reasons outside the trial are listed, each with its
reason, in `tools/ci-selfhosted/excluded-runs.txt`, and not counted.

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
by mold, and the build dir is the shared one that `~/.cargo/config.toml`'s
`build-dir` names. The runner tools never write that path down:
`tools/ci-selfhosted/build-dir.sh` reads the build dir root from
`cargo metadata`, and fails unless `build-dir` has the shape
`<root>{workspace-root}/target`. So when the data disk moved from
`/mnt/data2` to `/mnt/data` (2026-12-07), only the cargo config changed.
The hooks and the logger use the copy `install.sh` puts beside them in
`~/actions-runner/trial/bin`.

Before that it checks the checkout's build dir was built at the checkout's own
path (a stamp file, `.built-for-checkout`), and empties it otherwise. Cargo
doesn't rebuild when only the path changes, but `env!("CARGO_MANIFEST_DIR")`
is baked into the test binaries, so a build dir moved from another path runs
tests that read their fixtures from the old one. That happened to runner 1
on 2026-12-04: its build dir was phase 1's, moved from
`~/actions-runner/postrinch`, and every test reading a fixture failed with
`NotFound` (the `postrinch-render`, `postrinch-thunderbird` and import tests).
`install.sh` now deletes the old build dir instead of moving it.
Build dirs made before the stamp existed have none, so each runner empties
its own once, on its first job after this change, and rebuilds from kache.

Deliberate differences from `ci.yml`, each a possible cause of disagreement:

- **Toolchain and system libraries** are the machine's (rustup `stable`,
  Kubuntu's GTK and libxdo), not a fresh `dtolnay/rust-toolchain` and
  `apt-get`. Each job prints the versions it used.
- **No `rust-cache`.** The build dir persists on the machine.
- **Cargo config** is the machine's `~/.cargo/config.toml`: mold, compressed
  debug info, `build-dir` under `/mnt/data/cargo-build`, and the kache compiler
  cache shared with every other checkout (behind `rustc-threads`).
- **The video library and clips** are restored from the cache `ci.yml` saves
  and never saved from here. On a miss (a change under `tools/libmpv`) the
  shadow builds them itself, with Docker, which runs outside the runner's
  priority limits.
- **GreenMail's jar** stays in the runner's own cache folder instead of
  `actions/cache`; the script still checks it against `tools/greenmail.pin`.
- **One job at a time.** GitHub runs up to 20 of a public repository's
  jobs side by side; the runner here runs one (three in phases 2 and 3),
  and further jobs wait for it to come free. Wall times include that wait, as they would if the
  runners did the real checks, and `compare.py` records each job's wait on
  both sides.
- **A shared, loaded machine.** The runners share Joe's desktop with his own
  work and the agents' builds, at low priority. Their times depend on that
  load, so the results give the test job's time by load as well.

## The runners

Installed by `tools/ci-selfhosted/install.sh [RUNNERS]` (idempotent, default
one), in user space:

- `actions/runner` v2.338.2 from its GitHub release, sha256 checked against
  the release notes, once per instance in `~/actions-runner/postrinch-N`,
  each registered to `joeleaver/postrinch` only as `<host>-warm-N`, labels
  `self-hosted, Linux, X64, warm`. Each runs one job at a time, in its own
  work dir and so its own warm build dir (about 24 GiB each); all share
  kache's store.
- Systemd **user** units (`tools/ci-selfhosted/units/`): the template
  `postrinch-runner@.service`, one instance per runner, all in
  `builds-postrinchci.slice`, started together by `postrinch-runners.target`.
- **The budget, shared by all the runners** (the slice), sized for three
  runners on joe-laptop (24 threads, 60 GB RAM): `CPUWeight=50`,
  `CPUQuota=1600%` (16 of 24 threads), `MemoryHigh=20G`, `MemoryMax=24G`,
  `MemorySwapMax=4G`. Each instance also runs at `Nice=10`,
  `IOSchedulingClass=idle`, `CARGO_BUILD_JOBS=6`. Earlier budgets: phase 2
  on joe-laptop, `postrinch-runners.slice`, 16 cores and 32 GB, 8 cargo
  jobs per runner; phase 3 on beastie (32 threads, ~30 GB), 16 threads and
  `MemoryHigh=10G`/`MemoryMax=12G` for three runners (the slice peaked at
  10.7 GiB); phase 4 on beastie, 8 threads and `MemoryHigh=6G`/`MemoryMax=8G`
  for one runner at 4 cargo jobs.
- **Why the slice nests under `builds.slice`.** On joe-laptop, `builds.slice`
  holds every build on the machine, below the couch session: `CPUWeight=10`
  against a game's 100, `MemoryHigh=32G` and
  `MemoryMax=36G` for all builds together, which leaves a game, Kodi and the
  desktop 24 GB, and while a game runs a CPU and disk cap on top. That setup
  is Joe's offload tool's (the private `joeleaver/offload`, which also sends
  heavy runs from beastie to joe-laptop, in `builds-offload.slice` beside the
  runners). As a child of `builds.slice`, the runners count against its cap
  and yield to games with it, and get half the CPU weight of the runs
  offloaded from beastie, which an agent is waiting on. Nesting is also
  what keeps the limits working at all: the rustc wrapper (`rustc-threads`)
  moves every compile into `builds.slice` unless it is there already, so a
  slice outside it would lose its compiles to `builds.slice`. (On beastie,
  in phases 3 and 4, `builds.slice` capped the memory of every build at
  `MemoryHigh=14G`, `MemoryMax=18G`, to keep earlyoom off Joe's desktop
  apps; it covered builds only, and on 2026-12-08 the rest of the machine
  ran short of memory too, earlyoom killed the runners' processes and
  failed five runs, and the trial dropped to one runner.)
- **Isolation:** jobs get a HOME of their own (`~/actions-runner/postrinch-N/home`),
  emptied before every job as a hosted runner's is (keeping only the link to
  kache's config and GreenMail's checked jar), and no `DISPLAY`, Wayland or
  session D-Bus, so tests can't touch Joe's real Postrinch data, config,
  keyring or screen. `CARGO_HOME` and `RUSTUP_HOME`
  are Joe's, and the sandbox's `~/.config/kache` links to Joe's, so the warm
  caches are shared. The jobs' PATH, set in the runner unit, leaves out
  `~/.local/bin`, whose `cargo` is another project's wrapper.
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
  `--since` and `--until` take UTC times, to pair one phase's runs only. Each job's wait
  for a runner (run created → job started) is recorded on both sides.
- **Machine impact:** `postrinch-runner-logger.service` starts and stops with
  the runners. Every 10 s it logs load average, the runners' combined CPU and
  memory (their slice) and which jobs are running (from the runners' job
  hooks); every 2 minutes it times a fixed `cargo check` probe at normal
  priority, outside the runners' slice, standing in for Joe's other
  sessions; every hour it logs the runners' disk use. The job-completed hook
  records kache's hits and misses for the job's build tree. Data:
  `~/actions-runner/trial/data/{samples,jobs,kache,disk}.csv`; earlier
  phases' are kept beside it (see "Status").
- **Tables:** `tools/ci-selfhosted/summarize.py pairs.jsonl [data dir]
  [--since T] [--until T]` prints the tables for the results below; give it
  the phase's `--since` and `--until` where a data dir holds two phases
  (3 and 4), and it leaves excluded runs' jobs out. Timing counts only runs whose warm-setup
  check passed and that didn't build the video library on a cache miss.

## Results

### Phase 1: one runner (interim, 2026-12-03)

34 counted pairs, 33 agreeing. The one disagreement was a timing-fragile
test (`a_failed_pass_is_retried` in
`crates/postrinch-sync/tests/keep_in_sync.rs`, which allows 500 ms for two
passes) failing on the loaded runner.

Wall times favoured GitHub (warm medians: `ci.yml` 7.3 min, shadow 14.8),
but two things in the setup, not the warm build, caused that:

- **Queueing.** GitHub started its `test` jobs a median 0.1 min after the run
  was created (p90 2.2, max 25.6, n=34). The one runner did every job in
  turn: its `test` jobs waited a median 6.6 min (p90 77, max 86).
- **Load.** The shadow `test` job's own time, by the machine's load during
  it, against GitHub's median of 7.0 min:

  | load1 during the job | jobs | median min | fastest min |
  |---|---|---|---|
  | 0–20 | 10 | 2.4 | 1.9 |
  | 20–50 | 16 | 3.6 | 2.7 |
  | 50–90 | 25 | 8.3 | 1.6 |
  | 90+ | 6 | 8.0 | 3.9 |

  On a quiet machine the warm runner ran the test job about 3× faster than
  GitHub; under the agents' load, at low priority, it was slower.

The idle load median was 2.8; with a job running, 61 (p95 113). kache hit
rates: `test` median 18% (cargo's warm build dir rebuilds only the changed
crates, which are kache misses), `video` 94%. Build dir 24 GiB.

So phase 2 runs three runners, to take queueing out, with a larger shared
CPU budget.

### Phase 2: three runners on joe-laptop

Written up with phase 3, from GitHub's records. By 2026-12-08 the laptop
runners were failing most jobs at the warm check (`cargo is not on PATH`),
and they were deregistered at 19:14 UTC; runs that failed the warm check
don't count toward timing.

### Phase 3: three runners on beastie

Ended at 22:21 UTC on its first day. From 20:10 UTC the machine ran short
of memory and earlyoom killed the runners' compilers and job processes;
the five runs that failed that way are excluded (`excluded-runs.txt`).
Written up with phase 4.

### Phase 4: one runner on beastie

From 2026-12-09 15:50 UTC to its end, every job failed the warm check
with `cargo is not on PATH`, as phase 2's had on joe-laptop. The cause was
the runner's PATH, not the machines: the unit starts the runner with
`run.sh`, which hands it the systemd user manager's PATH, and only the
runner's own service wrapper (`runsvc.sh`) reads the `.path` file
`install.sh` wrote. The user manager's PATH includes `~/.cargo/bin` only
while a desktop session has imported its environment into it, so the
runners worked until the machine restarted and failed every job after.
The unit now sets PATH itself. The runs that failed this way are excluded
(`excluded-runs.txt`). Written up with phase 5.

### Phase 5: three runners on joe-laptop

Collecting: the aim is at least 15 paired runs. This section is filled in
when the trial ends.

Not quite like-for-like with the earlier phases: before the PATH fix, the
runners worked only when they had a desktop session's PATH, which also had
`~/.local/bin`. From phase 5 the jobs get only the PATH the unit sets. The
trial's scripts call every tool from `~/.local/bin` by full path, so this
changes nothing known, but a step that relies on such a tool by bare name
now fails rather than silently using it.

First paired run (re-run of shadow run 48994651460, commit of
2026-12-12): `test (self-hosted)` took 17m19s on a build dir new to
joe-laptop (kache's store warm), against 18m18s to 25m03s for
`test (ubuntu-latest)` on the same commit in three `ci.yml` runs. The
next, on PR #221, took 12m07s.

## Rollback

One command, from a checkout of this repository:

```bash
tools/ci-selfhosted/rollback.sh
```

It stops and disables the runners' and the logger's units and removes them,
deregisters every runner and deletes its folder and build dir, disables the
shadow workflow on GitHub at once, and opens a pull request deleting the
workflow and `tools/ci-selfhosted`. The measurements in
`~/actions-runner/trial/data` are kept.
