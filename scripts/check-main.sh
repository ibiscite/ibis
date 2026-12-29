#!/usr/bin/env bash
# Run on a Mac: test a commit, and say on it whether it passed. GitHub then asks
# for no Mac of its own for that commit.
#   scripts/dev.sh check main [COMMIT]   main's last commit, or the one named, again
#   scripts/dev.sh check pull NUMBER     a pull request from this repository, joined
#                                        with main as GitHub joins it
# Exit: 0 passed, 1 a test or the build failed, 2 it could not run. Only 0 and 1
# mark the commit. A second one waits for the first; other builds get in between its steps.
set -euo pipefail
could_not_run() { echo "Could not test ${name:-this}: $1" >&2; exit 2; }
[[ $(uname -s) == Darwin ]] || could_not_run "this needs a Mac."
root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
mkdir -p "$root/.local"
# They share one checkout. Before looking anything up, which can be old after a wait.
if [[ ! ${IBIS_CHECK_MAIN:-} ]]; then
  IBIS_CHECK_MAIN=1 exec /usr/bin/lockf -k "$root/.local/check-main.lock" bash "$0" "$@"
fi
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
checkout=$root/.worktrees/check-main
log=$root/.local/check-main.log
git worktree prune
if [[ -e $checkout/.git ]]; then git -C "$checkout" checkout --quiet --force --detach "$commit"
else git worktree add --quiet --detach "$checkout" "$commit"; fi || could_not_run "$checkout is not usable."
cd "$checkout"
unset CARGO_TARGET_DIR

# "Test Mac core" on GitHub runs the same tests. Main's own time tells whether it saw this main.
# With IBIS_CHECK_CORE=1 they run here anyway.
core_passed() {
  local since main=$commit
  if [[ $pull ]]; then main=$commit^1; fi
  since=$(git log -1 --format=%ct "$main") || return
  [[ $(gh api "$repo/commits/$marked/check-runs?check_name=Test%20Mac%20core" --jq "any(.check_runs[];
    .app.slug == \"github-actions\" and .conclusion == \"success\" and (.started_at | fromdateiso8601) >= $since)") == true ]]
}
# One to three failing app tests run once more, alone, on the same build. The commit then names them.
again=
app_tests() {
  local failed count
  bash scripts/dev.sh check native && return
  # Only when every test ran and nothing else went wrong.
  grep -q "^Test Suite 'All tests' failed" "$log" && ! grep -q 'changed preferences in the real home' "$log" || return 1
  failed=$(sed -nE "s/^Test Case '-\[([^ ]+) ([^]]+)\]' failed.*/\1\/\2/p" "$log" | sort -u)
  count=$(grep -c . <<<"$failed") || return 1
  (( count <= 3 )) || return 1
  echo "$(date +%T) once more: ${failed//$'\n'/, }"
  bash scripts/dev.sh check native --filter "^(${failed//$'\n'/|})\$" || return 1
  # A filter that finds nothing passes too.
  [[ $(sed -nE 's/.*Executed ([0-9]+) tests?,.*/\1/p' "$log" | tail -1) == "$count" ]] || return 1
  again=$(sed 's|.*/||' <<<"$failed" | paste -sd, - | sed 's/,/, /g')
}
# Each step takes its own turn, and pauses first so that a build that waits gets in.
without=
steps() {
  echo "$(date +%T) Mac app tests" && app_tests && sleep 2 &&
  echo "$(date +%T) app" && bash scripts/dev.sh build && sleep 2 || return
  # GitHub's Macs have no Word, so nothing else sees whether Word understands these scripts.
  if [[ -d "/Applications/Microsoft Word.app" ]]; then
    echo "$(date +%T) scripts for Word" &&
    bash scripts/dev.sh check tests -p ibis --lib --run-ignored all \
      -E 'test(/^word::desktop::/) - test(compare_word_readings)' && sleep 2 || return
  else
    echo "The scripts for Word were not compiled: Microsoft Word is not in /Applications."
    without=", but Word is missing there, so its scripts were not compiled"
  fi
  if [[ ! ${IBIS_CHECK_CORE:-} ]] && core_passed; then echo "$(date +%T) GitHub has run the core tests on a Mac"; return; fi
  # The bridge's own tests ran with the app's. Leaving ibis out saves compiling its tests, which run on Linux.
  echo "$(date +%T) core tests" && bash scripts/dev.sh check tests --workspace --exclude ibis --exclude ibis-native-ffi &&
  echo "$(date +%T) done"
}
if steps >"$log" 2>&1; then
  result=success code=0 text="Passed on the maintainer's Mac$without"
  # GitHub takes 140 characters.
  if [[ $again ]]; then text="Passed on the second try: $again$without"; text=${text:0:140}; fi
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
echo "$name (${marked:0:8}): $result. ${again:+Passed on the second try: $again. }Everything it printed is in $log"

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
