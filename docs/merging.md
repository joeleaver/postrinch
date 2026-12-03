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
| **Per PR** | a pull request into `develop` | one job on Linux: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` |
| **Per landing** | every push to `develop`; a pull request into `main` | the above, plus the GreenMail smoke test (`tools/greenmail-smoke.sh`) and the Linux video test |
| **Per release** | every push to `main` (a promotion); tags; nightly on `develop`; on demand (`gh workflow run ci.yml --ref <branch>`) | everything on Linux and Windows: tests, the Windows version check, video on both. macOS too on a major release tag (`v1.0.0`…) |

A newer push to `develop` (or to a PR) cancels the run it supersedes, so
while merges come in quickly each landing run covers several of them. Runs
on `main` and on tags are never cancelled: each has a concurrency group of
its own ref and commit.

The libmpv workflow (`libmpv.yml`, the video library built and run in each
Linux distribution and on Windows) runs on a push to `develop` or `main` that
changes the library's sources, never on a pull request. Run it on a branch
by hand: `gh workflow run libmpv.yml --ref <branch>`.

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

`main` is protected by the repository ruleset "main: promotion only": GitHub
refuses a push to it that is not a fast-forward, and refuses to delete it, with
no one exempt. Never add `--force`. GitHub can't tell one agent's push from
another's here (they all push as the repository's owner), so a fast-forward
of anything but a green `develop` commit is still possible: "only promotion
moves `main`" holds by this process. Never push or merge anything else to it.

## Urgent fixes

An urgent fix for what's live still goes through `develop` and promotion. If
`develop` can't be promoted in time, open a pull request into `main`: it runs
the landing tier itself. Merge it when green and reviewed, then merge `main`
back into `develop` through a pull request.
