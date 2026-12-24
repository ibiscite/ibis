#!/usr/bin/env bash
# Run on a Mac: test a commit of main, its last one by default, and say on the
# commit whether it passed. A commit that is named is tested again.
#   scripts/dev.sh check main [COMMIT]
# Exit: 0 passed, 1 a test or the build failed, 2 it could not run. Only 0 and 1
# mark the commit. It takes no lock, so whoever schedules it must.
set -euo pipefail
could_not_run() { echo "Could not test main: $1" >&2; exit 2; }
[[ $(uname -s) == Darwin ]] || could_not_run "this needs a Mac."
repo=repos/ibiscite/ibis
git fetch --quiet origin main || could_not_run "GitHub did not answer."
commit=$(git rev-parse --verify --quiet --end-of-options "${1:-origin/main}^{commit}") || could_not_run "there is no commit $1."
git merge-base --is-ancestor "$commit" origin/main || could_not_run "${commit:0:8} is not on main."
if [[ ! ${1:-} ]]; then
  state=$(gh api "$repo/commits/$commit/status" --jq '[.statuses[] | select(.context == "Mac")][0].state // "none"') ||
    could_not_run "GitHub did not answer."
  if [[ $state == success ]]; then echo "Main (${commit:0:8}) has passed on a Mac."; exit; fi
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
if bash scripts/dev.sh check native >"$log" 2>&1 &&
   bash scripts/dev.sh check tests -E 'not rdeps(=ibis)' >>"$log" 2>&1; then
  result=success code=0 text="Passed on the maintainer's Mac"
else
  # A test or a compiler names what is wrong. Anything else, such as a full disk
  # or a missing tool, says nothing about the commit.
  faults=$(grep -E '^error\[E|\.(swift|rs):[0-9]+(:[0-9]+)?: error:|: error: -\[|^ +(FAIL|TIMEOUT|SIG[A-Z]+) \[|panicked at|Test .* (failed|recorded an issue)' "$log" | head -20 || true)
  [[ $faults ]] || { tail -5 "$log" >&2; could_not_run "see $log"; }
  echo "$faults"
  result=failure code=1 text="Failed on the maintainer's Mac"
fi
gh api "$repo/statuses/$commit" -f context=Mac -f state=$result -f description="$text" --silent ||
  could_not_run "${commit:0:8} is a $result, but GitHub did not take the result."
echo "Main (${commit:0:8}): $result. Everything it printed is in $log"
exit $code
