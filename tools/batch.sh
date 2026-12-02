#!/usr/bin/env bash
# Carries reviewed pull requests to main in batches (docs/merging.md).
#
#   tools/batch.sh mark 96     marks PR 96 ready at its current head: the
#                              `batch-ready` label plus a comment naming the
#                              head that was reviewed
#   tools/batch.sh             batches every open PR labelled `batch-ready`
#   tools/batch.sh 96 97 99    batches just these
#
# A PR is batched only if it is open, targets main, carries the label, its
# latest `batch-ready <sha>` comment by the account running this (the one
# that marks PRs) names its current head (so a commit
# pushed after the review is never batched unreviewed), and CI's run on that
# head finished green with every other check. One that isn't, or that
# conflicts with the PRs before it, is left out and named.
#
# The batch is built in a worktree of its own, so this checkout is not
# touched. When the batch's pull request is merged, GitHub marks each PR in
# it merged, as their commits are then on main.
set -euo pipefail

repo_root=$(git rev-parse --show-toplevel)
cd "$repo_root"

marker_re='^batch-ready [0-9a-f]{40}$'
# Only a marker this account wrote counts: the repository is public, so
# anyone, a PR's own author included, can write a comment that looks like one.
me=$(gh api user --jq .login)

if [ "${1:-}" = mark ]; then
  n=${2:?usage: tools/batch.sh mark <pr>}
  head=$(gh pr view "$n" --json headRefOid --jq .headRefOid)
  gh pr edit "$n" --add-label batch-ready >/dev/null
  gh pr comment "$n" --body "batch-ready $head" >/dev/null
  echo "#$n is ready at $head."
  exit 0
fi

if [ $# -gt 0 ]; then
  prs=("$@")
else
  mapfile -t prs < <(gh pr list --label batch-ready --state open --limit 200 \
    --json number --jq 'sort_by(.number) | .[].number')
fi
if [ ${#prs[@]} -eq 0 ]; then
  echo "No pull request is labelled batch-ready." >&2
  exit 1
fi

# Why PR $1 (head $2) may not be batched, or nothing if it may.
not_ready() {
  local n=$1 head=$2 info=$3 marked ci
  [ "$(jq -r .state <<<"$info")" = OPEN ] || { echo "not open"; return; }
  [ "$(jq -r .baseRefName <<<"$info")" = main ] ||
    { echo "targets $(jq -r .baseRefName <<<"$info"), not main"; return; }
  [ "$(jq -r '[.labels[].name] | index("batch-ready") != null' <<<"$info")" = true ] ||
    { echo "not labelled batch-ready"; return; }
  marked=$(jq -r --arg re "$marker_re" --arg me "$me" \
    '[.comments[] | select(.author.login == $me) | .body | select(test($re))]
     | last // "" | sub("^batch-ready "; "")' <<<"$info")
  [ "$marked" = "$head" ] ||
    { echo "marked ready at ${marked:-no head}, but its head is now $head"; return; }
  ci=$(gh run list --workflow ci.yml --commit "$head" --event pull_request --limit 1 \
    --json status,conclusion --jq '.[0] // empty | "\(.status) \(.conclusion)"')
  [ "$ci" = "completed success" ] || { echo "CI on its head: ${ci:-not run}"; return; }
  jq -e '[.statusCheckRollup[] | (.conclusion // .state // "")]
         | all(. == "SUCCESS" or . == "SKIPPED" or . == "NEUTRAL")' <<<"$info" >/dev/null ||
    echo "a check on its head did not pass"
}

git fetch -q origin main
branch="batch/$(date -u +%Y-%m-%d-%H%M%S)"
work=$(mktemp -d)
git worktree add -q --detach "$work" origin/main
cleanup() {
  git worktree remove --force "$work" >/dev/null 2>&1 || true
  git branch -D "$branch" >/dev/null 2>&1 || true
}
trap cleanup EXIT
git -C "$work" switch -q -c "$branch"

taken=()
left=()
for n in "${prs[@]}"; do
  info=$(gh pr view "$n" \
    --json state,baseRefName,labels,headRefOid,title,statusCheckRollup,comments)
  head=$(jq -r .headRefOid <<<"$info")
  why=$(not_ready "$n" "$head" "$info")
  if [ -n "$why" ]; then
    left+=("#$n ($why)")
    continue
  fi
  git -C "$work" fetch -q origin "pull/$n/head"
  if [ "$(git -C "$work" rev-parse FETCH_HEAD)" != "$head" ]; then
    left+=("#$n (its head moved while the batch was built)")
    continue
  fi
  title=$(jq -r .title <<<"$info")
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
