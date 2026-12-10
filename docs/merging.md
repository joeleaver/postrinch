# How work reaches main

Work lands on **`develop`** through reviewed pull requests, and tested
`develop` commits are **promoted** to **`main`**. `develop` is the default
branch on GitHub, so pull requests and new worktrees start from it. Nothing
reaches `main` except a promotion (or, rarely, an urgent fix; see below).

The reason is time. Several pieces of work run at once, and their pull
requests share CI's runners, so every job a PR runs makes every other PR wait.
A PR therefore runs one quick job, and the slower checks run once per landing
or once per release (`.github/workflows/ci.yml`).

## The three tiers of checks

| Tier | When it runs | What runs |
|---|---|---|
| **Per PR** | a pull request into `develop` | one job on Linux: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` (which includes the Social window's visual tests over the demo store, `ui/social_visual_*`, 8 to 11 seconds each, run in parallel) |
| **Per landing** | every push to `develop`; a pull request into `main` | the above, plus the GreenMail smoke test (`tools/greenmail-smoke.sh`), the OFSCP interop test against Forumall and re-ofscp (`tools/ofscp-interop.sh`), the Linux video test, the ink sweep (every character the rule editor shows is drawn with ink, `rule_field_ink_tests.rs`) and calls' codecs on a machine without them (`codecs`, `docs/calls-codecs.md`) |
| **Per release** | every push to `main` (a promotion); tags; nightly on `develop`; on demand (`gh workflow run ci.yml --ref <branch>`) | everything on Linux and Windows: tests, the Windows version check, video on both, the OFSCP interop test and the ink sweep on Linux, calls' codecs (`codecs`) on both. macOS too on a major release tag (`v1.0.0`…) |

A newer push to `develop` (or to a PR) cancels the run it supersedes, so
while merges come in quickly each landing run covers several of them. Runs
on `main` and on tags are never cancelled: each has a concurrency group of
its own ref and commit.

The libmpv workflow (`libmpv.yml`, the video library built and run in each
Linux distribution and on Windows) runs on a push to `develop` or `main` that
changes the library's sources, never on a pull request. Run it on a branch
by hand: `gh workflow run libmpv.yml --ref <branch>`.

### Caches, and the video library's store

The repository's Actions caches share GitHub's 10 GB, and past it the least
recently used go first. Two rules keep that from costing runs:

- **rust-cache saves on `develop` only** (`save-if` in `ci.yml` and
  `release.yml`). Every other run restores `develop`'s, the default branch's:
  pull requests, `main` (Windows' caches come from the nightly run) and tags,
  whose own caches no later run could read.
- **The video library is built once per change of `tools/libmpv`**, not once
  per eviction (`libmpv-build.yml`). After the cache, a run looks in the
  store: assets of the prerelease `libmpv-builds`, one
  `libmpv-<linux|windows>-<hash of tools/libmpv>.tar.zst` each
  (`tools/libmpv-store.sh`). A change under `tools/libmpv` gives a new hash,
  so its landing run still builds the library afresh. The prerelease is never
  the latest release, so the app's updater and the site don't see it; don't
  publish, edit or delete it. Old assets can be deleted once no branch or
  release tag still has their hash: a run that needs one again just builds
  it.

  **Who writes it.** Only `ci.yml`, on a push to `develop` or `main`: its
  `libmpv-store` job (`libmpv-store.yml`) stores what the store lacks, however
  the run got it. Pull requests, tags, `libmpv.yml` and runs by hand only
  read. That job is not among the `landing` job's needs, so storing can never
  make a good commit's landing red, nor hold it up. A brief outage is a
  warning and the next push stores the library. A failure no retry fixes (the
  caller stopped granting `id-token: write`, `attestations: write` or
  `contents: write`) fails the `libmpv-store` job and says why in the run's
  summary. That run is red while `landing` stays green: the commit is fine,
  so don't revert it, fix the store.

  **Trust.** A release ships, and signs, the library it gets from the store,
  so an asset must be one our reviewed code built. Any run whose token may
  write the repository's contents could replace or rename an asset: a pull
  request from this repository that edits a workflow, or a modified workflow
  run by hand. None of them can forge where it came from. So the store job
  attests each asset (`actions/attest-build-provenance`, signed through
  Sigstore with the run's OIDC identity) under the asset's name, and a run
  uses an asset only when all of these hold:
  - its download matches the SHA-256 GitHub recorded for it;
  - `gh attestation verify` finds an attestation whose signer is
    `.github/workflows/libmpv-store.yml` at `refs/heads/develop` or
    `refs/heads/main` of this repository, made on a GitHub-hosted runner;
  - that attestation's certificate says whose run called the store: its
    `sourceRepositoryRef` is `refs/heads/develop` or `refs/heads/main`, its
    `buildTrigger` is `push`, and its `buildConfigURI` is
    `https://github.com/<repo>/.github/workflows/ci.yml@` followed by that same
    ref. The signer alone isn't enough: any workflow on any branch, or a pull
    request from this repository that edits `ci.yml`, can call
    `libmpv-store.yml@develop` and so sign as it. The caller fields refuse
    those runs, and dispatched or scheduled ones;
  - that same attestation's subject has both the file's SHA-256 and the
    asset's own name, so a genuine library of another hash or system,
    re-uploaded under this name, is refused.

  Anything else, including an unreadable store, is a miss: the run builds the
  library, and a push to `develop` or `main` replaces the asset. Extraction
  refuses absolute paths and `..`, and doesn't keep the archive's owners.

  **Concurrent stores.** Nothing serializes store jobs, so none waits in a
  queue that could cancel it. Each uploads under a name of its own run
  (`<asset>.part-<run>-<attempt>`) and renames it to the asset's name only
  once complete. GitHub refuses the rename while an asset has that name: if
  that one is trusted, the job drops its own upload; if not, it was planted
  or is broken (only finished, attested uploads are ever renamed), so the job
  deletes it and renames again. `.part-` uploads older than six hours belong
  to dead runs and are deleted.

## An ordinary pull request

1. Branch from `develop` and open the pull request against `develop`.
2. It runs the per-PR job, about 6 minutes.
3. An independent reviewer reviews it (git-autonomy). Fix what blocks it.
4. When it is reviewed, has no open blocker and its per-PR check is green on
   its current head, merge it into `develop`:
   `gh pr merge <n> --merge --match-head-commit <sha>`.

The author's part ends at that merge. Whoever watches `develop` (the master
session) watches the landing run.

## A red develop

A red landing run on `develop` stops the line. Whoever watches `develop` finds
the merge that broke it (the failing test usually says; otherwise run the
landing checks on the merges in between) and reverts it at once:

```bash
git revert -m 1 <merge commit>   # on a branch from develop, through a PR
```

The failure goes back to that PR's author, who fixes it in a new pull request.
Don't fix forward on a red `develop` while others keep merging on top of it.

The verdict is the `landing` status. A run whose only failure is the
`libmpv-store` job, with `landing` green, is not a red landing: fix the store
("Caches, and the video library's store" above) without reverting anything.

## Promotion

Promote a `develop` commit whose landing run passed, whenever `develop` is
green and holds something worth shipping: at least daily while work is
landing, and always before a release.

```bash
git fetch origin
git push origin <sha>:main    # refused unless it is a fast-forward
```

Pushing to `main` runs the release tier on that commit. Tag a release only on
a `main` commit whose release-tier run passed (`release.yml` builds and
publishes from the tag). If the release tier fails, `main` is not released:
the fix lands on `develop` like any other and is promoted again.

GitHub enforces this with two repository rulesets, with no one exempt (agents
push as the repository's owner, an admin):

- **"main: promotion only"**: no push to `main` that is not a fast-forward, no
  deleting it, and the commit must carry a successful `landing` status posted
  by GitHub Actions. The `landing` job in `ci.yml` posts that status, only on a
  landing run (a push to `develop`, or a pull request into `main`), and only as
  `success` when every landing job succeeded. A commit whose landing run was
  cancelled by a newer push has none: promote the newer commit. A status posted
  by hand, with a personal token, doesn't count. A pull request into `main`
  (an urgent fix) must also be up to date with `main` before it merges, so
  what lands is what its landing run tested.
- **"develop: reviewed PRs only"**: changes reach `develop` only through a pull
  request whose `test (ubuntu-latest)` check passed; no force-push, no deleting
  it. The self-hosted trial job is not required.

Never add `--force`, and never post a `landing` status by hand.

## Urgent fixes

An urgent fix for what's live still goes through `develop` and promotion. If
`develop` can't be promoted in time, open a pull request into `main`: it runs
the landing tier itself. Merge it when green and reviewed, then merge `main`
back into `develop` through a pull request.
