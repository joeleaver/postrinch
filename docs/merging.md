# How work reaches main

Work reaches main in **batches**. Each change gets its own pull request and
its own review, but CI's slow part (the Windows test job, about 25 minutes
against Linux's 6) runs once per batch instead of once per pull request.

## An ordinary pull request

1. Open it against `main` from its own branch, as usual.
2. CI runs the quick jobs: `cargo fmt`, `clippy`, the Linux test suite, the
   GreenMail smoke test and the Linux video test (`.github/workflows/ci.yml`).
   Windows doesn't run here.
3. An independent reviewer reviews it. Fix what blocks it, and push.
4. When it is reviewed, has no open blocker and its quick checks pass on its
   current head, label it **`batch-ready`**:
   `gh pr edit <n> --add-label batch-ready`.
   Don't merge it yourself. Your part is done; say so and stop waiting.

A change pushed after the label goes on needs its quick checks to pass again
before it can be batched. Take the label off if the PR stops being ready.

## A batch

Whoever coordinates the work (the master session) gathers the ready PRs:

```bash
tools/batch.sh            # every open PR labelled batch-ready
tools/batch.sh 96 97      # or just these
```

The script builds a `batch/<date>-<time>` branch from `main` in a worktree of
its own, merges each ready PR's current head into it (`--no-ff`, one merge
commit per PR), pushes it and opens one pull request to `main`. A PR that
isn't ready, whose checks aren't green, or that conflicts with the PRs before
it is left out and named.

A `batch/*` pull request runs **everything**: Linux and Windows, tests and
video. When it is green, merge that exact head:

```bash
gh pr merge <batch PR> --merge --match-head-commit <sha>
```

GitHub then marks each pull request in the batch merged, as its commits are
on `main`. Delete the batch branch afterwards.

### When a batch fails

Find which PR broke it (the failing test usually says; otherwise rebuild the
batch without suspects). Take that PR's `batch-ready` label off, tell its
session what failed, and build a new batch from the rest. Never merge a red
batch, and never fix a PR inside the batch branch: the fix belongs on the
PR's own branch, where it is reviewed.

## Pushes to main and tags

Every push to `main` and every major release tag runs the full suite as
well, so `main` is always known good on both systems.
