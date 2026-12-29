#!/usr/bin/env bash
# Keep Ibis checkouts on this computer from filling the disk.
#
# - A linked worktree goes when main has all of its work, it is clean, nothing runs in it and
#   nothing changed for an hour. One without work of its own waits a day. One that holds
#   ignored notes loses only its builds. Uncommitted or unmerged work is never touched.
# - A build folder goes when it was idle for 3 days. While all of them together are over
#   60 GB, the longest unused goes. This covers target/ in every checkout and the
#   ibis-target* folders beside them and in the home folder. Cargo's incremental data goes
#   after 6 hours.
# - ibis-* folders in the temporary folder go after a day, Xcode's build folders of Ibis and
#   the pictures in .local/ after 3 days.
#
# `git config ibis.sweep true` runs this after a build, every three hours at most.
# Usage: bash scripts/sweep.sh [--dry-run]
set -uo pipefail
[ -n "${CI:-}" ] && exit 0
dry=false; [ "${1:-}" = --dry-run ] && dry=true
common=$(git -C "${IBIS_SWEEP_REPO:-$(dirname "$0")}" rev-parse --path-format=absolute --git-common-dir) || exit 1
cd "$common/.." || exit 1
main=$(pwd -P)

# One sweep at a time. A lock left by a crashed run expires after an hour.
lock="$common/ibis-sweep.lock"
find "$lock" -maxdepth 0 -mmin +60 -exec rmdir {} + 2>/dev/null
mkdir "$lock" 2>/dev/null || exit 0
trap 'rmdir "$lock"' EXIT
touch "$common/ibis-swept"

remove() { echo "remove $1 ($2)"; $dry || rm -rf "$1"; }
# Whether anything in a folder changed in the last so many minutes.
changed() { [ -n "$(find "$1" -name .git -prune -o -type f -mmin "-$2" -print -quit 2>/dev/null)" ]; }
# Whether a program runs from a folder or was started in it.
programs=$(ps ax -o command= 2>/dev/null
  lsof -a -d cwd -Fn 2>/dev/null | sed -n 's/^n\(.*\)/\1\//p'
  for process in /proc/[0-9]*/cwd; do echo "$(readlink "$process" 2>/dev/null)/"; done)
in_use() { grep -qF -e "$1/" <<<"$programs"; }

# How many minutes a finished worktree must have been idle. Fails while main lacks some of its work.
finished() {
  local base commit
  base=$(git merge-base "$1" origin/main 2>/dev/null) || return 1
  [ "$base" = "$(git rev-parse "$1")" ] && { echo 1440; return; }
  # A squash merge has another commit: at one since they parted, merging the work changes nothing.
  while read -r commit; do
    [ "$(git merge-tree --write-tree "$commit" "$1" 2>/dev/null)" = "$(git rev-parse "$commit^{tree}")" ] && { echo 60; return; }
  done < <(git rev-list --first-parent --max-count=200 "$base..origin/main")
  return 1
}

# Ignored files a build or a test writes again.
rebuilt='^(target|node_modules|website/dist|native/macos/\.(build|swiftpm)|native/windows/.*/(bin|obj)|crates/ibis-csl/tests/conformance/suite)(/|$)|(__pycache__/?|\.DS_Store|\.log)$'

checkouts() { git worktree list --porcelain | sed -n 's/^worktree //p'; }

git fetch -q origin main 2>/dev/null
while read -r checkout; do
  # The main checkout has a .git folder. `dev.sh check main` keeps check-main, so its next build is short.
  [ -f "$checkout/.git" ] && [[ $checkout != */.worktrees/check-main ]] || continue
  git worktree list --porcelain | grep -A4 -xF "worktree $checkout" | sed '/^$/,$d' | grep -q '^locked' && continue
  idle=$(finished "$(git -C "$checkout" rev-parse HEAD)") || continue
  status=$(git -C "$checkout" status --porcelain --ignored=matching) || continue
  grep -qv '^!! ' <<<"${status:-!! }" && continue
  in_use "$checkout" || changed "$checkout" "$idle" && continue
  if sed -n 's/^!! //p' <<<"$status" | grep -qvE "$rebuilt|^$"; then
    for build in "$checkout"/{target,native/macos/.build}; do [ -d "$build" ] && remove "$build" "finished, notes stay"; done
  else
    echo "remove $checkout (main has all of it)"
    $dry || git worktree remove "$checkout"
  fi
done < <(checkouts)
$dry || git worktree prune

# Build folders, the longest unused first: when each was last used, its size in KB and its path.
targets=$({ checkouts | sed 's/$/\/target/'; ls -d "$main"/../ibis-target* "$HOME"/ibis-target* 2>/dev/null; } | sort -u |
  while read -r target; do
    [ -d "$target" ] && ! in_use "$target" && ! changed "$target" 3 || continue
    $dry || find "$target" -maxdepth 4 -path '*/incremental/*' -prune -mmin +360 -exec rm -rf {} +
    used=$(find "$target" -maxdepth 3 -type d ! -name incremental -exec stat -c %Y {} + 2>/dev/null ||
      find "$target" -maxdepth 3 -type d ! -name incremental -exec stat -f %m {} +)
    echo "$(sort -n <<<"$used" | tail -1) $(du -sk "$target" | cut -f1) $target"
  done | sort -n)
together=$(awk '{ kb += $2 } END { print kb + 0 }' <<<"$targets")
while read -r used size target; do
  [ -n "$target" ] || continue
  if [ "$used" -lt $(($(date +%s) - 3 * 86400)) ]; then remove "$target" "idle for 3 days"
  elif [ "$together" -gt $((60 << 20)) ]; then remove "$target" "all builds together are over 60 GB"
  else continue; fi
  together=$((together - size))
done <<<"$targets"

find "${TMPDIR:-/tmp}" "$HOME/Library/Developer/Xcode/DerivedData" -mindepth 1 -maxdepth 1 -type d \
  \( -name 'ibis-*' -o -name 'Ibis*' \) -user "$(id -u)" -mmin +1440 2>/dev/null |
  while read -r scratch; do
    days=1; [[ $scratch == */DerivedData/* ]] && days=3
    # A checkout is never scratch, but Xcode keeps those of packages.
    [ $days = 1 ] && [ -n "$(find "$scratch" -name .git -print -quit 2>/dev/null)" ] && continue
    in_use "$scratch" || changed "$scratch" $((days * 1440)) || remove "$scratch" scratch
  done
$dry || checkouts | while read -r checkout; do
  find "$checkout/.local" -type f -mmin +4320 \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.webp' -o -iname '*.gif' \
    -o -iname '*.mov' -o -iname '*.mp4' -o -iname '*.webm' \) -delete 2>/dev/null
done
echo "$(df -Pk "$main" | awk 'NR == 2 { print int($4 / 1048576) }') GB free."
