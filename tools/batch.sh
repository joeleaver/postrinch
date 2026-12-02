#!/usr/bin/env bash
# Gathers reviewed pull requests into one `batch/*` branch and opens the
# pull request that carries them to main (docs/merging.md).
#
#   tools/batch.sh            every open PR labelled `batch-ready`
#   tools/batch.sh 96 97 99   just these
#
# Each PR must be open, labelled `batch-ready` and have its quick checks
# passed on its current head; one that isn't, or that conflicts with the PRs
# before it, is left out and named. The batch is built in a worktree of its
# own, so this checkout is not touched. When the batch's pull request is
# merged, GitHub marks each PR in it merged, as their commits are then on
# main.
set -euo pipefail

repo_root=$(git rev-parse --show-toplevel)
cd "$repo_root"

if [ $# -gt 0 ]; then
  prs=("$@")
else
  mapfile -t prs < <(gh pr list --label batch-ready --state open \
    --json number --jq 'sort_by(.number) | .[].number')
fi
if [ ${#prs[@]} -eq 0 ]; then
  echo "No pull request is labelled batch-ready." >&2
  exit 1
fi

git fetch -q origin main
branch="batch/$(date -u +%Y-%m-%d-%H%M)"
work=$(mktemp -d)
git worktree add -q --detach "$work" origin/main
cleanup() { git worktree remove --force "$work" >/dev/null 2>&1 || true; }
trap cleanup EXIT
git -C "$work" switch -q -c "$branch"

taken=()
left=()
for n in "${prs[@]}"; do
  info=$(gh pr view "$n" --json state,labels,headRefOid,title,statusCheckRollup)
  state=$(jq -r .state <<<"$info")
  ready=$(jq -r '[.labels[].name] | index("batch-ready") != null' <<<"$info")
  head=$(jq -r .headRefOid <<<"$info")
  title=$(jq -r .title <<<"$info")
  # Every check run on the head must have finished well; none may be absent.
  checks=$(jq -r '
    [.statusCheckRollup[] | (.conclusion // .state // "")] as $c
    | if ($c | length) == 0 then "none"
      elif all($c[]; . == "SUCCESS" or . == "SKIPPED" or . == "NEUTRAL")
      then "green" else "not green" end' <<<"$info")
  if [ "$state" != OPEN ] || [ "$ready" != true ] || [ "$checks" != green ]; then
    left+=("#$n ($state, batch-ready: $ready, checks: $checks)")
    continue
  fi
  git -C "$work" fetch -q origin "pull/$n/head"
  if [ "$(git -C "$work" rev-parse FETCH_HEAD)" != "$head" ]; then
    left+=("#$n (its head moved while the batch was built)")
    continue
  fi
  if git -C "$work" merge -q --no-ff --no-edit \
      -m "Merge pull request #$n: $title" "$head" >/dev/null 2>&1; then
    taken+=("$n")
  else
    git -C "$work" merge --abort
    left+=("#$n (conflicts with the PRs before it in this batch)")
  fi
done

if [ ${#taken[@]} -eq 0 ]; then
  echo "Nothing to batch. Left out:" >&2
  printf '  %s\n' "${left[@]}" >&2
  exit 1
fi

git -C "$work" push -q -u origin "$branch"
list=$(printf -- '- #%s\n' "${taken[@]}")
title="Batch: $(printf '#%s, ' "${taken[@]}" | sed 's/, $//')"
body=$(printf '%s\n\n%s\n\n%s\n' \
  "Carries these reviewed pull requests to main together; CI runs the full suite (Linux and Windows) once for all of them (docs/merging.md)." \
  "$list" "🤖 Generated with [Claude Code](https://claude.com/claude-code)")
gh pr create --base main --head "$branch" --title "$title" --body "$body"

if [ ${#left[@]} -gt 0 ]; then
  echo "Left out:"
  printf '  %s\n' "${left[@]}"
fi
