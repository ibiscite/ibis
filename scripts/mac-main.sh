#!/usr/bin/env bash
# Test main on this Mac every hour, so a merge that GitHub had no Mac for does
# not stay untested. `scripts/dev.sh check main` does the test and marks the
# commit; this only decides when: nobody has used the Mac for 5 minutes, it is on
# mains power and not busy, and 4 GB of memory and 25 GB of disk are free. A
# commit is tested once, whether it passed or failed.
#
# This is a schedule and not a GitHub runner because the repository is public: a
# runner would let a stranger's pull request run code on this Mac.
# Usage: bash scripts/mac-main.sh [--now|--install|--uninstall]
#   --now  test even when someone is using the Mac
set -uo pipefail
[ "$(uname)" = Darwin ] || { echo 'mac-main.sh runs on a Mac.' >&2; exit 2; }
label=org.ibiscite.mac-main
log="$HOME/.cache/ibis-mac-main.log"
lock="$HOME/.ibis-mac-check.lock"
root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)") || exit 2
mkdir -p "$HOME/.cache"

case "${1-}" in
  '' | --now) ;;
  --install | --uninstall)
    plist="$HOME/Library/LaunchAgents/$label.plist"
    launchctl bootout "gui/$(id -u)/$label" 2>/dev/null
    rm -f "$plist"
    [ "$1" = --install ] || { echo 'Stopped.'; exit 0; }
    mkdir -p "$(dirname "$plist")"
    # The schedule runs main's latest copy of this script. PATH is this shell's,
    # so it finds the same Node, Rust and gh.
    xml() { sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g'; }
    cat > "$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array>
    <string>/bin/bash</string><string>-c</string>
    <string>git fetch -q origin main &amp;&amp; git show origin/main:scripts/mac-main.sh | /bin/bash -s</string>
  </array>
  <key>WorkingDirectory</key><string>$(xml <<< "$root")</string>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>$(xml <<< "$PATH")</string></dict>
  <key>StartInterval</key><integer>3600</integer>
  <key>ProcessType</key><string>Background</string>
</dict></plist>
EOF
    launchctl bootstrap "gui/$(id -u)" "$plist" || exit 1
    echo "Testing main here every hour while nobody uses this Mac (log: $log)"
    exit 0 ;;
  *) echo 'Usage: mac-main.sh [--now|--install|--uninstall]' >&2; exit 2 ;;
esac

say() { echo "$(date '+%Y-%m-%d %H:%M') $*" | tee -a "$log"; }
later() { say "waiting: $*"; exit 0; }

cd "$root" && git fetch -q origin main || later 'GitHub does not answer'
commit=$(git rev-parse origin/main)
state=$(gh api "repos/ibiscite/ibis/commits/$commit/status" \
  --jq '[.statuses[] | select(.context == "Mac")][0].state // "none"') || later 'GitHub does not answer'
# GitHub's own mark is "pending" until a Mac has answered.
case "$state" in success | failure) exit 0 ;; esac

if [ "${1-}" != --now ]; then
  idle=$(ioreg -c IOHIDSystem | awk '/"HIDIdleTime"/ { print int($NF / 1e9); exit }')
  [ "${idle:-0}" -ge 300 ] || later 'someone is using this Mac'
  [[ $(pmset -g batt) == *'AC Power'* ]] || later 'on battery'
  busy=$(sysctl -n vm.loadavg | awk -v n="$(sysctl -n hw.ncpu)" '{ print ($2 > n * 0.6) }')
  [ "$busy" = 0 ] || later 'this Mac is busy'
fi
memory=$(vm_stat | awk '/page size of/ { size = $8 } /Pages (free|inactive|speculative|purgeable)/ { n += $NF }
  END { print int(n * size / 1048576) }')
[ "$memory" -ge 4096 ] || later "only $memory MB of memory is free"
disk=$(df -m "$HOME" | awk 'NR == 2 { print $4 }')
[ "$disk" -ge 25600 ] || later "only $disk MB of disk is free"

if ! mkdir "$lock" 2>/dev/null; then
  kill -0 "$(cat "$lock/pid" 2>/dev/null || echo 0)" 2>/dev/null && later 'another Mac check runs'
  rm -rf "$lock"
  mkdir "$lock" || exit 1
fi
echo $$ > "$lock/pid"
target="$root/.worktrees/check-main/target"
finish() {
  # What is left makes the next run several times faster.
  size=$(du -sm "$target" 2>/dev/null | cut -f1)
  [ "${size:-0}" -gt 15360 ] && rm -rf "$target"
  rm -rf "$lock"
}
trap finish EXIT
trap 'exit 1' INT TERM

# This main's own copy tests it. A hung test must not hold the lock for ever, and
# macOS has no timeout command.
git show "$commit:scripts/check-main.sh" > "$lock/check.sh" || exit 1
nice -n 10 perl -e 'setpgrp; $SIG{ALRM} = $SIG{TERM} = sub { $SIG{TERM} = "IGNORE"; kill TERM => -$$; sleep 5; exit 124 };
  alarm 5400; $p = fork // die; exec @ARGV unless $p; waitpid $p, 0; exit($? >> 8 || ($? ? 1 : 0))' \
  bash "$lock/check.sh" "$commit" > "$lock/said" 2>&1 < /dev/null &
test=$!
trap 'kill "$test"; wait "$test"; exit 1' INT TERM
wait "$test"
result=$?
say "$(tail -5 "$lock/said")"
[ "$result" = 1 ] && osascript -e 'on run argv' -e 'display notification (item 1 of argv) with title "Ibis"' -e 'end run' \
  "Main at ${commit:0:8} fails on the Mac" > /dev/null
exit "$result"
