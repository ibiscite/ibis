#!/usr/bin/env bash
# Keep Ibis checkouts on this machine from filling the disk.
#
# 1. Worktrees. A linked worktree is removed when it is clean, nothing runs
#    inside it and it is finished: its pull request merged with this head, or
#    main holds everything it changed, and nothing changed for an hour. A closed
#    one, and one without work of its own, waits a day. A finished tree that
#    keeps ignored notes loses only its build output.
# 2. Build output, in every checkout including the main one and in the shared
#    folders beside them (ibis-target*, here and in the home folder).
#    Incremental data nothing used for 6 hours goes: Cargo never deletes it.
#    target/ goes once the checkout's own files, or the shared folder, are idle
#    for IBIS_SWEEP_STALE_DAYS (3). Past IBIS_SWEEP_TARGET_MB (20480), the
#    builds of Ibis's own crates go, then the rest. When all of them together
#    pass IBIS_SWEEP_TOTAL_MB (61440), the longest unused go first. A target
#    written in the last 3 minutes, or one a program runs from, stays.
# 3. Scratch: ibis-* folders in the temporary folder untouched for a day, Ibis
#    Xcode DerivedData idle for the stale days, and screenshots and clips in
#    each checkout's .local/ untouched for the stale days. Notes there stay.
#
# Uncommitted work, notes, live locks and branches are never touched.
# The last line says what one run freed and what is free now.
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
      # bash alone would open a window at each run. An idle task would be
      # stopped as soon as someone touches the computer.
      $scheduled && powershell -NoProfile -Command "
        \$run = New-ScheduledTaskAction -Execute \"\$env:windir\\System32\\conhost.exe\" -Argument '--headless \"$(cygpath -w "$(command -v bash)")\" -lc \"bash ''$runner'' --scheduled >> ''$log'' 2>&1\"'
        \$when = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Hours 3)
        \$how = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
        Register-ScheduledTask -Force -TaskName IbisSweep -Action \$run -Trigger \$when -Settings \$how" >/dev/null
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
total=$(( ${IBIS_SWEEP_TOTAL_MB:-61440} * 1024 ))
gh=${IBIS_SWEEP_GH:-gh}
common=$(git -C "${IBIS_SWEEP_REPO:-$(dirname "$self")}" rev-parse --path-format=absolute --git-common-dir) || exit 1
cd "$common/.." || exit 1
main=$(pwd -P)

say() { $quiet || echo "$@"; }
kb() { du -sk "$@" 2>/dev/null | awk '{s += $1} END {print s + 0}'; }
gone() { $dry || rm -rf "$@" 2>/dev/null; }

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
  if git merge-base --is-ancestor "$head" origin/main 2>/dev/null; then echo "$day already on main"; return; fi
  landed "$head" && echo "$idle main has all of it"
}

# Whether main took everything this head changed, under whatever branch name it
# was squashed: at some commit since they parted, merging it changes nothing.
landed() {
  local base commit
  base=$(git merge-base "$1" origin/main 2>/dev/null) || return 1
  while IFS= read -r commit; do
    [ "$(git merge-tree --write-tree "$commit" "$1" 2>/dev/null)" = "$(git rev-parse "$commit^{tree}")" ] && return 0
  done < <(git rev-list --first-parent --max-count=200 "$base..origin/main")
  return 1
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

# Windows deletes the note when its owner dies. Elsewhere its lock goes away.
building() {
  local note target
  for note in "$HOME"/.cache/ibis-build/target-*; do
    [ -f "$note" ] || continue
    IFS= read -r target < "$note" || continue
    # A checkout or shared folder can contain the target. Windows spells paths two ways.
    while [[ $target == */* && ! $1 -ef $target ]]; do target=${target%/*}; done
    [[ $1 -ef $target ]] || continue
    if [ "$os" != windows ] && "${PYTHON:-python3}" -c '
import fcntl
try:
    fcntl.flock(0, fcntl.LOCK_SH | fcntl.LOCK_NB)
except BlockingIOError:
    raise SystemExit(1)
' < "$note"; then continue; fi
    return 0
  done
  return 1
}

freed=0
sweep() {
  local path=$1 head=$2 branch=$3 locked=$4 why wait size extra
  # The main checkout holds its own .git folder. Its path is written in two ways on Windows.
  [ -d "$path/.git" ] || [ ! -d "$path" ] && return
  # `dev.sh check main` keeps this one, so the next commit builds only what changed.
  [[ $path == */.worktrees/check-main ]] && return
  if [ -n "$locked" ] && live_lock "$locked"; then return; fi
  why=$(finished "$branch" "$head") || return
  wait=${why%% *} why=${why#* }
  [ -z "$(git -C "$path" status --porcelain 2>/dev/null)" ] || { say "keep $path: uncommitted work"; return; }
  in_use "$path" && { say "keep $path: in use"; return; }
  building "$path" && { say "keep $path: needed by a build"; return; }
  [ -n "$(find "$path" -name .git -prune -o -mmin "-$wait" -print -quit 2>/dev/null)" ] && { say "keep $path: changed in the last $wait minutes"; return; }
  size=$(kb "$path")
  extra=$(git -C "$path" status --porcelain --ignored=matching 2>/dev/null | sed -n 's/^!! //p' |
    grep -v -E "$rebuilt")
  if [ -n "$extra" ]; then
    size=$(kb "$path/target" "$path/native/linux/target" "$path/native/macos/.build")
    [ "$size" -gt 0 ] || return
    say "clear the builds in $path ($why; keeps ignored $(head -1 <<<"$extra"))"
    gone "$path/target" "$path/native/linux/target" "$path/native/macos/.build"
  else
    say "remove $path ($why)"
    if ! $dry; then
      [ -n "$locked" ] && git worktree unlock "$path"
      git worktree remove "$path" || return
    fi
  fi
  freed=$((freed + size))
}

running() { grep -qF -e "$1/" <<<"$(ps ax -o command= 2>/dev/null)"; }

# Why this target must stay now, if it must.
busy() {
  if building "$1"; then echo 'needed by a build'
  elif in_use "$1" || running "$1"; then echo 'a program runs from it'
  elif [ -n "$(find "$1" -type f -mmin -3 -print -quit 2>/dev/null)" ]; then echo 'being written'; fi
}

# Keeps one target small: all of it goes when it is idle, otherwise its old
# incremental data, and more once it is over the cap.
trim() {
  local target=$1 checkout=${2:-} why before size old crate crates
  [ -d "$target" ] || return
  before=$(kb "$target")
  why=$(busy "$target")
  if [ -n "$why" ]; then
    [ "$before" -le "$cap" ] || say "keep $target ($((before / 1048576)) GB): $why"
    return
  fi
  if [ -z "$(find "${checkout:-$target}" \( -name .git -o -path "$checkout/target" -o -name node_modules -o -name .local \
      -o -name .worktrees -o -name worktrees \) -prune -o -type f -mmin "-$stale" -print -quit 2>/dev/null)" ]; then
    say "clear $target ($((before / 1024)) MB, idle for ${IBIS_SWEEP_STALE_DAYS:-3} days)"
    gone "$target"
    freed=$((freed + before))
    return
  fi
  size=$before
  old=$(find "$target" -maxdepth 4 -mindepth 2 -path '*/incremental/*' -prune -mmin +360 -print 2>/dev/null)
  if [ -n "$old" ]; then
    $dry || while IFS= read -r crate; do rm -rf "$crate"; done <<<"$old"
    $dry || size=$(kb "$target")
    say "trim $target ($(((before - size) / 1024)) MB of old incremental data)"
  fi
  if [ "$size" -gt "$cap" ]; then
    say "trim $target ($((size / 1048576)) GB is over the cap)"
    if ! $dry; then
      crates=()
      while IFS= read -r crate; do crates+=(-p "$crate"); done < <(cd "${checkout:-$main}" &&
        cargo metadata --no-deps --offline --format-version 1 2>/dev/null | tr '{' '\n' |
          sed -n 's/^"name":"\([^"]*\)","version":.*"id":"path+file.*/\1/p')
      # Cargo waits here for a build that has just started.
      [ ${#crates[@]} -gt 0 ] && (cd "${checkout:-$main}" &&
        cargo clean --quiet --offline --target-dir "$target" "${crates[@]}")
      size=$(kb "$target")
      # Then the dependencies too. The compile cache brings those back.
      [ "$size" -le "$cap" ] || { gone "$target"; size=0; }
    fi
  fi
  freed=$((freed + before - size))
}

# Every build folder: the checkouts' own, then the shared ones beside them and
# in the home folder, which Cargo marks. One a line, with its checkout.
targets() {
  local line folder tag
  git worktree list --porcelain | sed -n 's/^worktree //p' | while IFS= read -r line; do
    for folder in "$line/target" "$line/native/linux/target"; do
      [ -d "$folder" ] && printf '%s\t%s\n' "$folder" "$line"
    done
  done
  for tag in "$main"/../ibis-target*/CACHEDIR.TAG "$main"/../ibis-target*/*/CACHEDIR.TAG \
    "$HOME"/ibis-target*/CACHEDIR.TAG "$HOME"/ibis-target*/*/CACHEDIR.TAG; do
    [ -f "$tag" ] && (cd "$(dirname "$tag")" && printf '%s\t\n' "$(pwd -P)")
  done | sort -u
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

while IFS=$'\t' read -r target checkout; do trim "$target" "$checkout"; done < <(targets)

# All of them together, the longest unused first.
sum=0 all=''
while IFS=$'\t' read -r target checkout; do
  size=$(kb "$target")
  sum=$((sum + size))
  used=$(find "$target" -maxdepth 3 -type d ! -name incremental -exec stat $([ "$os" = mac ] && echo '-f %m' || echo '-c %Y') {} + 2>/dev/null | sort -n | tail -1)
  all+="${used:-0} $size $target"$'\n'
done < <(targets)
if [ "$sum" -gt "$total" ]; then
  while read -r used size target; do
    [ -n "$target" ] && [ "$sum" -gt "$total" ] || continue
    why=$(busy "$target")
    [ -z "$why" ] || { say "keep $target ($((size / 1048576)) GB): $why"; continue; }
    say "clear $target ($((size / 1048576)) GB; all builds together are over $((total / 1048576)) GB)"
    gone "$target"
    sum=$((sum - size)) freed=$((freed + size))
  done < <(sort -n <<<"$all")
fi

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
  # A checkout is never scratch: the worktrees above decide about it. Xcode keeps packages' checkouts.
  [[ $scratch == "${tmp%/}"/* ]] && [ -n "$(find "$scratch" -name .git -print -quit 2>/dev/null)" ] &&
    { say "keep $scratch: a checkout"; continue; }
  [ -n "$(find "$scratch" -mmin -1440 -print -quit 2>/dev/null)" ] && continue
  size=$(kb "$scratch")
  say "clear $scratch (scratch)"
  gone "$scratch"
  freed=$((freed + size - $($dry && echo 0 || kb "$scratch")))
done < <(find "${tmp%/}" -mindepth 1 -maxdepth 1 -type d \( -name 'ibis-*' -o -name 'Ibis*' \) -user "$(id -u)" -mmin +1440 2>/dev/null
         [ "$os" = mac ] && find "$HOME/Library/Developer/Xcode/DerivedData" -mindepth 1 -maxdepth 1 -type d \
           \( -iname 'ibis*' -o -iname 'IbisNative*' \) -mmin "+$stale" 2>/dev/null)

say "$($dry && echo 'Would free' || echo 'Freed') $((freed / 1024)) MB. $(df -Pk "$main" | awk 'NR == 2 {print int($4 / 1048576)}') GB free."
