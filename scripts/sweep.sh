#!/usr/bin/env bash
# Free the disk that finished checkouts of this repository hold.
#
# A linked worktree is removed when it is clean, nothing runs inside it and it
# is finished: its pull request merged with this head and nothing changed for
# an hour, or it was closed or is already on main and nothing changed for a day. A finished tree that keeps ignored notes loses only
# its build output. The main checkout, uncommitted work and live locks are
# never touched, and branches stay. Usage: bash scripts/sweep.sh [--dry-run]
set -uo pipefail

dry=false quiet=false
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry=true ;;
    --quiet) quiet=true ;;
    *) echo 'Usage: sweep.sh [--dry-run] [--quiet]' >&2; exit 2 ;;
  esac
done
[ -n "${CI:-}" ] && exit 0

idle=${IBIS_SWEEP_IDLE_MINUTES:-60}
gh=${IBIS_SWEEP_GH:-gh}
common=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --path-format=absolute --git-common-dir) || exit 1
cd "$common/.." || exit 1
main=$(pwd -P)

say() { $quiet || echo "$@"; }
kb() { du -sk "$1" 2>/dev/null | awk '{print $1}'; }

# One sweep at a time; a lock left by a crashed run expires after an hour.
lock="$common/ibis-sweep.lock"
find "$lock" -maxdepth 0 -mmin +60 -exec rmdir {} + 2>/dev/null
mkdir "$lock" 2>/dev/null || { say 'Another sweep is running.'; exit 0; }
trap 'rmdir "$lock"' EXIT

git fetch -q origin main 2>/dev/null
cwds=$( { lsof -a -d cwd -Fn 2>/dev/null | sed -n 's/^n//p'
          for p in /proc/[0-9]*/cwd; do readlink "$p" 2>/dev/null; done; } | sort -u)

# Prints how long a finished branch must sit idle, or fails while it is open.
# A merged pull request counts only while the tree still holds what merged:
# a thread that reuses its branch afterwards waits like any other tree.
finished() {
  local branch=$1 head=$2 info state day=$((24 * 60))
  info=$("$gh" pr list --head "$branch" --state all --json state,headRefOid \
    --jq 'if any(.[]; .state == "OPEN") then "OPEN" else "\(.[0].state // "") \(.[0].headRefOid // "")" end' 2>/dev/null)
  state=${info%% *}
  [ "$state" = OPEN ] && return 1
  if [ "$state" = MERGED ] && [ "${info#* }" = "$head" ]; then echo "$idle pull request merged"; return; fi
  if [ "$state" = CLOSED ] && [ "${info#* }" = "$head" ]; then echo "$day pull request closed"; return; fi
  git merge-base --is-ancestor "$head" origin/main 2>/dev/null && echo "$day already on main"
}

# Build output, caches and test scratch that a fresh checkout rebuilds.
rebuilt='^(target|node_modules|website/dist|native/macos/\.(build|swiftpm)|native/windows/.*/(bin|obj)|fuzz/(target|artifacts|coverage|corpus|cached-corpus)|crates/ibis-csl/tests/conformance/suite)(/|$)|(__pycache__/?|\.DS_Store|\.log|\.pending-snap|\.snap\.new)$'

# A lock is live while the process it names runs. Claude agents name theirs.
live_lock() {
  local pid
  pid=$(sed -n 's/.*(pid \([0-9][0-9]*\).*/\1/p' <<<"$1")
  [ -z "$pid" ] || kill -0 "$pid" 2>/dev/null
}

freed=0
sweep() {
  local path=$1 head=$2 branch=$3 locked=$4 why wait size extra
  [ "$path" = "$main" ] || [ ! -d "$path" ] && return
  if [ -n "$locked" ] && live_lock "$locked"; then return; fi
  why=$(finished "$branch" "$head") || return
  wait=${why%% *} why=${why#* }
  [ -z "$(git -C "$path" status --porcelain 2>/dev/null)" ] || { say "keep $path: uncommitted work"; return; }
  grep -qxF -e "$path" <<<"$cwds" || grep -qF -e "$path/" <<<"$cwds" && { say "keep $path: in use"; return; }
  [ -n "$(find "$path" -name .git -prune -o -mmin "-$wait" -print -quit 2>/dev/null)" ] && { say "keep $path: changed in the last $wait minutes"; return; }
  size=$(kb "$path")
  extra=$(git -C "$path" status --porcelain --ignored=matching 2>/dev/null | sed -n 's/^!! //p' |
    grep -v -E "$rebuilt")
  if [ -n "$extra" ]; then
    [ -d "$path/target" ] || return
    size=$(kb "$path/target")
    say "clear $path/target ($why; keeps ignored $(head -1 <<<"$extra"))"
    $dry || rm -rf "$path/target"
  else
    say "remove $path ($why)"
    if ! $dry; then
      [ -n "$locked" ] && git worktree unlock "$path"
      git worktree remove "$path" || return
    fi
  fi
  freed=$((freed + size))
}

path='' head='' branch='' locked=''
while IFS= read -r line; do
  case "$line" in
    'worktree '*) path=${line#worktree } ;;
    'HEAD '*) head=${line#HEAD } ;;
    'branch '*) branch=${line#branch refs/heads/} ;;
    locked*) locked=${line#locked}; locked=${locked:-locked} ;;
    '') [ -n "$branch" ] && sweep "$path" "$head" "$branch" "$locked"; path='' head='' branch='' locked='' ;;
  esac
done < <(git worktree list --porcelain; echo)
$dry || git worktree prune
say "$($dry && echo 'Would free' || echo 'Freed') $((freed / 1024)) MB."
