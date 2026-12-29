#!/usr/bin/env bash
# Run on a Mac: test a commit, and say on it whether it passed. GitHub then asks
# for no Mac of its own for that commit.
#   scripts/dev.sh check main [COMMIT]   main's last commit, or the one named, again
#   scripts/dev.sh check pull NUMBER     a pull request from this repository, joined
#                                        with main as GitHub joins it
# Exit: 0 passed, 1 a test or the build failed, 2 it could not run. Only 0 and 1
# mark the commit. It takes no lock, so whoever schedules it must.
set -euo pipefail
could_not_run() { echo "Could not test ${name:-this}: $1" >&2; exit 2; }
[[ $(uname -s) == Darwin ]] || could_not_run "this needs a Mac."
repo=repos/ibiscite/ibis
pull=
if [[ ${1:-} == pull ]]; then
  pull=${2:-} name="pull request ${2:-}"
  [[ $pull =~ ^[0-9]+$ ]] || could_not_run "name one by its number."
  # Anyone can open a pull request. Only code from this repository may run here.
  IFS=$'\t' read -r from state marked < <(gh api "$repo/pulls/$pull" --jq '[.head.repo.full_name, .state, .head.sha] | @tsv') ||
    could_not_run "GitHub did not answer."
  [[ $from == ibiscite/ibis ]] || could_not_run "it comes from ${from:-an unknown place}, not from this repository."
  [[ $state == open ]] || could_not_run "it is $state."
  git fetch --quiet origin "refs/pull/$pull/merge" || could_not_run "GitHub cannot join it with main. Is there a conflict?"
  commit=$(git rev-parse FETCH_HEAD)
  [[ $(git rev-parse "$commit^2") == "$marked" ]] || could_not_run "GitHub is still joining its last push with main. Try again in a minute."
else
  name=main
  git fetch --quiet origin main || could_not_run "GitHub did not answer."
  commit=$(git rev-parse --verify --quiet --end-of-options "${1:-origin/main}^{commit}") || could_not_run "there is no commit $1."
  git merge-base --is-ancestor "$commit" origin/main || could_not_run "${commit:0:8} is not on main."
  marked=$commit
  if [[ ! ${1:-} ]]; then
    state=$(gh api "$repo/commits/$commit/status" --jq '[.statuses[] | select(.context == "Mac")][0].state // "none"') ||
      could_not_run "GitHub did not answer."
    if [[ $state == success ]]; then echo "Main (${commit:0:8}) has passed on a Mac."; exit; fi
  fi
fi

# One checkout, kept, so the next commit builds only what changed.
root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
checkout=$root/.worktrees/check-main
log=$root/.local/check-main.log
mkdir -p "$root/.local"
git worktree prune
if [[ -e $checkout/.git ]]; then git -C "$checkout" checkout --quiet --force --detach "$commit"
else git worktree add --quiet --detach "$checkout" "$commit"; fi || could_not_run "$checkout is not usable."
cd "$checkout"
unset CARGO_TARGET_DIR
# One turn for all three, so no other build comes between them.
if bash scripts/serial.sh bash -c '
  bash scripts/dev.sh check native && bash scripts/dev.sh build &&
  bash scripts/dev.sh check tests -E "not rdeps(=ibis)"' >"$log" 2>&1; then
  result=success code=0 text="Passed on the maintainer's Mac"
else
  # A test or a compiler names what is wrong. Anything else, such as a full disk
  # or a missing tool, says nothing about the commit. Swift colours its errors.
  faults=$(sed $'s/\x1b\\[[0-9;]*m//g' "$log" | grep -E '^error\[E|\.(swift|rs):[0-9]+(:[0-9]+)?: error:|: error: -\[|^ +(FAIL|TIMEOUT|SIG[A-Z]+) \[|panicked at|Test .* (failed|recorded an issue)' | head -20 || true)
  [[ $faults ]] || { tail -5 "$log" >&2; could_not_run "see $log"; }
  echo "$faults"
  result=failure code=1 text="Failed on the maintainer's Mac"
fi
gh api "$repo/statuses/$marked" -f context=Mac -f state=$result -f description="$text" --silent ||
  could_not_run "${marked:0:8} is a $result, but GitHub did not take the result."
echo "$name (${marked:0:8}): $result. Everything it printed is in $log"

# A run that already asked GitHub for a Mac would wait for it. Stop it once only
# that is left, and let its first job look again: it finds the mark made above.
if [[ $pull && $result == success ]]; then
  run=$(gh api "$repo/actions/workflows/ci.yml/runs?head_sha=$marked&event=pull_request&per_page=1" --jq '.workflow_runs[0].id // empty')
  jobs() { gh api "$repo/actions/runs/$run/jobs?per_page=100" --jq "$1"; }
  for _ in {1..90}; do
    [[ $run ]] || break
    left=$(jobs '[.jobs[] | select(.status != "completed" and (.name | test("Mac|^Checks") | not))] | length') || left=1
    if [[ $left == 0 ]]; then
      if [[ $(jobs 'any(.jobs[]; .name | startswith("Checks")) and all(.jobs[]; .status == "completed")') != true ]]; then
        gh api -X POST "$repo/actions/runs/$run/cancel" --silent || true
        until [[ $(gh api "$repo/actions/runs/$run" --jq .status) == completed ]]; do sleep 5; done
      fi
      if [[ $(jobs 'any(.jobs[]; .name == "Checks" and .conclusion == "success")') != true ]]; then
        scope=$(jobs '.jobs[] | select(.name == "Scope") | .id')
        gh api -X POST "$repo/actions/jobs/$scope/rerun" --silent && echo "GitHub looks at $name again."
      fi
      break
    fi
    sleep 20
  done
fi
exit $code
