#!/usr/bin/env bash
# Keep Ibis checkouts on this machine from filling the disk.
#
# 1. Worktrees. A linked worktree is removed when it is clean, nothing runs
#    inside it and it is finished: its pull request merged with this head and
#    nothing changed for an hour, or it was closed or is already on main and
#    nothing changed for a day. A finished tree that keeps ignored notes loses
#    only its build output.
# 2. Build output, in every checkout including the main one. target/ goes once
#    the checkout's own files are idle for IBIS_SWEEP_STALE_DAYS (3). Past
#    IBIS_SWEEP_TARGET_MB (20480), the builds of Ibis's own crates go and the
#    dependencies stay. Cargo keeps every old build, so a busy checkout can gain
#    50 GB in a day. A target written in the last 3 minutes, or one a program
#    runs from, stays.
# 3. Scratch: ibis-* folders in the temporary folder untouched for a day, Ibis
#    Xcode DerivedData idle for the stale days, and screenshots and clips in
#    each checkout's .local/ untouched for the stale days. Notes there stay.
#
# Uncommitted work, notes, live locks and branches are never touched.
# --install runs it every few hours (launchd, cron or Task Scheduler) for this
# checkout, beside any other checkout already installed; --uninstall stops that.
# Usage: bash scripts/sweep.sh [--dry-run] [--quiet] [--install|--uninstall]
set -uo pipefail

dry=false quiet=false action=sweep
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry=true ;;
    --quiet) quiet=true ;;
    --install) action=install ;;
    --uninstall) action=uninstall ;;
    --scheduled) action=scheduled ;;
    *) echo 'Usage: sweep.sh [--dry-run] [--quiet] [--install|--uninstall]' >&2; exit 2 ;;
  esac
done
[ -n "${CI:-}" ] && exit 0

self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)/$(basename "${BASH_SOURCE[0]}")
roots="${XDG_CONFIG_HOME:-$HOME/.config}/ibis/sweep-roots"
label=org.ibiscite.sweep
case "$(uname -s)" in Darwin) os=mac ;; MINGW*|MSYS*|CYGWIN*) os=windows ;; *) os=linux ;; esac

# The schedule runs main's latest copy on each installed checkout, whatever
# branch that checkout has out.
if [ "$action" = scheduled ]; then
  # Keep the log short. The scheduler holds it open for appending.
  log="$HOME/.cache/ibis-sweep.log"
  [ -f "$log" ] && tail -n 400 "$log" > "$log.new" && cat "$log.new" > "$log" && rm -f "$log.new"
  date
  while IFS= read -r root; do
    [ -d "$root" ] || continue
    git -C "$root" fetch -q origin main 2>/dev/null
    git -C "$root" show origin/main:scripts/sweep.sh > "$roots.run" 2>/dev/null || continue
    IBIS_SWEEP_REPO=$root bash "$roots.run"
  done < "$roots"
  rm -f "$roots.run"
  exit 0
fi

if [ "$action" = install ] || [ "$action" = uninstall ]; then
  here=$(git -C "$(dirname "$self")" rev-parse --path-format=absolute --git-common-dir)/..
  here=$(cd "$here" && pwd -P)
  mkdir -p "$(dirname "$roots")"
  touch "$roots"
  grep -vxF "$here" "$roots" > "$roots.new"; mv "$roots.new" "$roots"
  [ "$action" = install ] && echo "$here" >> "$roots"
  runner="${XDG_CONFIG_HOME:-$HOME/.config}/ibis/sweep.sh"
  [ "$action" = install ] && cp "$self" "$runner"
  log="$HOME/.cache/ibis-sweep.log"
  mkdir -p "$HOME/.cache"
  scheduled=$([ -s "$roots" ] && echo true || echo false)
  case "$os" in
    mac)
      plist="$HOME/Library/LaunchAgents/$label.plist"
      launchctl bootout "gui/$(id -u)/$label" 2>/dev/null
      rm -f "$plist"
      if $scheduled; then
        mkdir -p "$(dirname "$plist")"
        cat > "$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array>
    <string>/bin/bash</string><string>$runner</string><string>--scheduled</string>
  </array>
  <key>EnvironmentVariables</key><dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
  </dict>
  <key>StartInterval</key><integer>10800</integer>
  <key>RunAtLoad</key><true/>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$log</string>
  <key>StandardErrorPath</key><string>$log</string>
</dict></plist>
EOF
        launchctl bootstrap "gui/$(id -u)" "$plist"
      fi
      ;;
    linux)
      if systemctl --user show-environment >/dev/null 2>&1; then
        units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
        systemctl --user disable --now ibis-sweep.timer >/dev/null 2>&1
        rm -f "$units/ibis-sweep.service" "$units/ibis-sweep.timer"
        if $scheduled; then
          mkdir -p "$units"
          printf '[Unit]\nDescription=Ibis sweep\n\n[Service]\nType=oneshot\nNice=10\nIOSchedulingClass=idle\nEnvironment=PATH=%s/.cargo/bin:/usr/local/bin:/usr/bin:/bin\nExecStart=/bin/bash -c "bash %s --scheduled >> %s 2>&1"\n' \
            "$HOME" "$runner" "$log" > "$units/ibis-sweep.service"
          printf '[Unit]\nDescription=Ibis sweep every few hours\n\n[Timer]\nOnBootSec=15min\nOnUnitActiveSec=3h\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n' \
            > "$units/ibis-sweep.timer"
          systemctl --user daemon-reload && systemctl --user enable --now ibis-sweep.timer >/dev/null
        else
          systemctl --user daemon-reload
        fi
      else
        { crontab -l 2>/dev/null | grep -v "# $label"
          $scheduled && echo "17 */3 * * * PATH=\$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin nice bash '$runner' --scheduled >> '$log' 2>&1 # $label"
        } | crontab -
      fi
      ;;
    windows)
      schtasks //Delete //F //TN IbisSweep >/dev/null 2>&1
      # A headless console: with Windows Terminal as the default terminal,
      # bash alone would open a window each time the computer goes idle.
      $scheduled && schtasks //Create //F //TN IbisSweep //SC ONIDLE //I 15 \
        //TR "\"$(cygpath -w -W)\\System32\\conhost.exe\" --headless \"$(cygpath -w "$(command -v bash)")\" -lc \"bash '$runner' --scheduled >> '$log' 2>&1\"" >/dev/null
      ;;
  esac
  if [ "$action" = install ]; then
    echo "Sweeping every few hours: $(tr '\n' ' ' < "$roots")(log: $log)"
  else
    echo "Stopped sweeping $here."
  fi
  exit 0
fi

idle=${IBIS_SWEEP_IDLE_MINUTES:-60}
stale=$(( ${IBIS_SWEEP_STALE_DAYS:-3} * 24 * 60 ))
cap=$(( ${IBIS_SWEEP_TARGET_MB:-20480} * 1024 ))
gh=${IBIS_SWEEP_GH:-gh}
common=$(git -C "${IBIS_SWEEP_REPO:-$(dirname "$self")}" rev-parse --path-format=absolute --git-common-dir) || exit 1
cd "$common/.." || exit 1
main=$(pwd -P)

say() { $quiet || echo "$@"; }
kb() { du -sk "$1" 2>/dev/null | awk '{s += $1} END {print s + 0}'; }
gone() { $dry || rm -rf "$@"; }

# One sweep at a time; a lock left by a crashed run expires after an hour.
lock="$common/ibis-sweep.lock"
find "$lock" -maxdepth 0 -mmin +60 -exec rmdir {} + 2>/dev/null
mkdir "$lock" 2>/dev/null || { say 'Another sweep is running.'; exit 0; }
trap 'rmdir "$lock"' EXIT

git fetch -q origin main 2>/dev/null
cwds=$( { lsof -a -d cwd -Fn 2>/dev/null | sed -n 's/^n//p'
          for p in /proc/[0-9]*/cwd; do readlink "$p" 2>/dev/null; done; } | sort -u)
in_use() { grep -qxF -e "$1" <<<"$cwds" || grep -qF -e "$1/" <<<"$cwds"; }

# Prints how long a finished branch must sit idle, or fails while it is open.
# A merged pull request counts only while the tree still holds what merged:
# a thread that reuses its branch afterwards waits like any other tree.
finished() {
  local branch=$1 head=$2 info='' state day=$((24 * 60))
  # A detached tree, such as a review checkout, has no pull request.
  [ -n "$branch" ] && info=$("$gh" pr list --head "$branch" --state all --json state,headRefOid \
    --jq 'if any(.[]; .state == "OPEN") then "OPEN" else "\(.[0].state // "") \(.[0].headRefOid // "")" end' 2>/dev/null)
  state=${info%% *}
  [ "$state" = OPEN ] && return 1
  if [ "$state" = MERGED ] && [ "${info#* }" = "$head" ]; then echo "$idle pull request merged"; return; fi
  if [ "$state" = CLOSED ] && [ "${info#* }" = "$head" ]; then echo "$day pull request closed"; return; fi
  git merge-base --is-ancestor "$head" origin/main 2>/dev/null && echo "$day already on main"
}

# Build output, caches and test scratch that a fresh checkout rebuilds.
rebuilt='^(target|native/linux/target|node_modules|website/dist|native/macos/\.(build|swiftpm)|native/windows/.*/(bin|obj)|fuzz/(target|artifacts|coverage|corpus|cached-corpus)|crates/ibis-csl/tests/conformance/suite)(/|$)|(__pycache__/?|\.DS_Store|\.log|\.pending-snap|\.snap\.new)$'

# A lock is live while the process it names runs. Claude agents name theirs.
live_lock() {
  local pid
  pid=$(sed -n 's/.*(pid \([0-9][0-9]*\).*/\1/p' <<<"$1")
  [ -z "$pid" ] && return 0
  if [ "$os" = windows ]; then tasklist //FI "PID eq $pid" 2>/dev/null | grep -q " $pid "
  else kill -0 "$pid" 2>/dev/null; fi
}

freed=0
sweep() {
  local path=$1 head=$2 branch=$3 locked=$4 why wait size extra
  [ "$path" = "$main" ] || [ ! -d "$path" ] && return
  if [ -n "$locked" ] && live_lock "$locked"; then return; fi
  why=$(finished "$branch" "$head") || return
  wait=${why%% *} why=${why#* }
  [ -z "$(git -C "$path" status --porcelain 2>/dev/null)" ] || { say "keep $path: uncommitted work"; return; }
  in_use "$path" && { say "keep $path: in use"; return; }
  [ -n "$(find "$path" -name .git -prune -o -mmin "-$wait" -print -quit 2>/dev/null)" ] && { say "keep $path: changed in the last $wait minutes"; return; }
  size=$(kb "$path")
  extra=$(git -C "$path" status --porcelain --ignored=matching 2>/dev/null | sed -n 's/^!! //p' |
    grep -v -E "$rebuilt")
  if [ -n "$extra" ]; then
    size=$(kb "$path/target" "$path/native/linux/target")
    [ "$size" -gt 0 ] || return
    say "clear $path/target ($why; keeps ignored $(head -1 <<<"$extra"))"
    gone "$path/target" "$path/native/linux/target"
  else
    say "remove $path ($why)"
    if ! $dry; then
      [ -n "$locked" ] && git worktree unlock "$path"
      git worktree remove "$path" || return
    fi
  fi
  freed=$((freed + size))
}

# The crates that live in this checkout, one a line.
own() {
  (cd "$1" && cargo tree --locked --offline --workspace --target all --prefix none --format '{p}' 2>/dev/null) |
    awk '/ \((\/|[A-Za-z]:)/ {print $1}' | sort -u
}

running() { grep -qF -e "$1/" <<<"$(ps ax -o command= 2>/dev/null)"; }

# Trims one checkout's build output: all of it when the checkout is idle,
# otherwise Ibis's own crates once it is over the cap.
trim() {
  local path=$1 target size crate crates
  for target in "$path/target" "$path/native/linux/target"; do
    [ -d "$target" ] || continue
    in_use "$target" && continue
    [ -n "$(find "$target" -mmin -3 -print -quit 2>/dev/null)" ] && continue
    running "$target" && continue
    size=$(kb "$target")
    if [ -z "$(find "$path" \( -name .git -o -name target -o -name node_modules -o -name .local -o -name .worktrees -o -name worktrees \) -prune \
        -o -type f -mmin "-$stale" -print -quit 2>/dev/null)" ]; then
      say "clear $target (idle for ${IBIS_SWEEP_STALE_DAYS:-3} days)"
      gone "$target"
      freed=$((freed + size))
    elif [ "$size" -gt "$cap" ]; then
      say "trim $target ($((size / 1048576)) GB is over the cap)"
      $dry && continue
      crates=()
      while IFS= read -r crate; do crates+=(-p "$crate"); done < <(own "$(dirname "$target")")
      # Cargo waits here for a build that has just started.
      [ ${#crates[@]} -gt 0 ] && (cd "$(dirname "$target")" && cargo clean --quiet --offline --target-dir "$target" "${crates[@]}")
      freed=$((freed + size - $(kb "$target")))
    fi
  done
}

path='' head='' branch='' locked=''
while IFS= read -r line; do
  case "$line" in
    'worktree '*) path=${line#worktree } ;;
    'HEAD '*) head=${line#HEAD } ;;
    'branch '*) branch=${line#branch refs/heads/} ;;
    locked*) locked=${line#locked}; locked=${locked:-locked} ;;
    '') [ -n "$head" ] && sweep "$path" "$head" "$branch" "$locked"; path='' head='' branch='' locked='' ;;
  esac
done < <(git worktree list --porcelain; echo)
$dry || git worktree prune

while IFS= read -r line; do
  case "$line" in 'worktree '*) [ -d "${line#worktree }" ] && trim "${line#worktree }" ;; esac
done < <(git worktree list --porcelain)

# Review captures that agents leave in .local/; they cannot delete them later
# without asking. Notes and other files stay.
media() {
  find "$1" -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.webp' -o -iname '*.gif' \
    -o -iname '*.heic' -o -iname '*.tiff' -o -iname '*.mov' -o -iname '*.mp4' -o -iname '*.webm' \) -mmin "+$stale" "${@:2}" 2>/dev/null
}
while IFS= read -r line; do
  case "$line" in 'worktree '*) ;; *) continue ;; esac
  notes="${line#worktree }/.local"
  [ -d "$notes" ] || continue
  size=$(media "$notes" -exec du -sk {} + | awk '{s += $1} END {print s + 0}')
  [ "$size" -gt 0 ] || continue
  say "clear $((size / 1024)) MB of old captures in $notes"
  $dry || { media "$notes" -delete; find "$notes" -mindepth 1 -type d -empty -delete 2>/dev/null; }
  freed=$((freed + size))
done < <(git worktree list --porcelain)

# Scratch from tests, captures and Xcode that nothing cleans up after a crash.
tmp=${TMPDIR:-/tmp}
while IFS= read -r scratch; do
  in_use "$scratch" && continue
  [ -n "$(find "$scratch" -mmin -1440 -print -quit 2>/dev/null)" ] && continue
  size=$(kb "$scratch")
  say "clear $scratch (scratch)"
  gone "$scratch"
  freed=$((freed + size))
done < <(find "${tmp%/}" -mindepth 1 -maxdepth 1 -type d \( -name 'ibis-*' -o -name 'Ibis*' \) -user "$(id -u)" -mmin +1440 2>/dev/null
         [ "$os" = mac ] && find "$HOME/Library/Developer/Xcode/DerivedData" -mindepth 1 -maxdepth 1 -type d \
           \( -iname 'ibis*' -o -iname 'IbisNative*' \) -mmin "+$stale" 2>/dev/null)

say "$($dry && echo 'Would free' || echo 'Freed') $((freed / 1024)) MB."
