#!/usr/bin/env bash
# Runs check.sh parts for this commit on one machine and records what passed.
#   bash scripts/check-remote.sh SYSTEM HOST SHA BASE PART...
# SYSTEM is Darwin, Linux or Windows; HOST is an ssh host, or "local" for this
# machine. SHA must be this worktree's clean HEAD and BASE its merge base with
# origin/main. A part that passed on SYSTEM at SHA and BASE is not run again:
# records are lines "BASE SYSTEM HOST PART" in .git/.../ibis-check/SHA, and only
# a record from the same system stands in. scripts/check-host.sh runs on the
# machine, in a warm slot, detached from ssh, so a dropped connection loses
# nothing. Exit status: 0 every part passed or cannot run there (each said),
# 1 a part failed, 3 the machine could not be reached or cannot run checks.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
[ "$#" -ge 5 ] || { echo 'Usage: bash scripts/check-remote.sh SYSTEM HOST SHA BASE PART...' >&2; exit 2; }
system=$1 host=$2 sha=$3 base=$4
shift 4
case "$system" in Darwin|Linux|Windows) ;; *) echo "Unknown system: $system" >&2; exit 2;; esac
source scripts/ci-checked-head.sh
[ "$(git rev-parse HEAD)" = "$sha" ] && working_tree_clean ||
  { echo "Only a clean checkout at $sha can be sent." >&2; exit 2; }

records="$(git rev-parse --git-path ibis-check)/$sha"
parts=()
for part in "$@"; do
  if [ -f "$records" ] &&
     awk -v b="$base" -v s="$system" -v p="$part" '$1 == b && $2 == s && $4 == p { found = 1 } END { exit !found }' "$records"; then
    echo "Already passed on $system at this commit: $part"
  else
    parts+=("$part")
  fi
done
[ "${#parts[@]}" -gt 0 ] || exit 0

run=$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
ssh_options=(-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=4 -o LogLevel=ERROR)
on_host() {
  if [ "$host" = local ]; then bash -s -- "$@"; return; fi
  local shell=bash
  [ "$system" != Windows ] || shell='"C:\Program Files\Git\bin\bash.exe"'
  ssh "${ssh_options[@]}" "$host" "$shell" -s -- "$@"
}
temporary=$(mktemp -d)
trap 'rm -rf -- "$temporary"' EXIT
# What start printed, and the run's log as followed: its size is where to resume.
started="$temporary/start" copy="$temporary/log"
: > "$started"; : > "$copy"

# Shows the run's output and turns its protocol lines into plain words.
show() {
  local line words
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$'\r'}
    case "$line" in
      "@@ibis-check $run "*)
        words=${line#"@@ibis-check $run "}
        case "$words" in
          'part '*' missing '*) words=${words#part }; echo "Not checked on $host: ${words%% *} (needs ${words#* missing })";;
          'unusable '*) echo "$host cannot run the checks: ${words#unusable }";;
          'failed '*) echo "Failed on $host: ${words#failed }";;
          'slot '*) echo "Running in slot ${words#slot } on $host.";;
        esac;;
      *) printf '%s\n' "$line";;
    esac
  done
}

if [ "$base" = "$sha" ] || git merge-base --is-ancestor "$sha" "$base"; then
  bundle() { :; }
else
  bundle() { git bundle create -q - HEAD --not "$base" | base64; }
fi
mode=detach
[ "$host" != local ] || mode=here
origin=$(git remote get-url origin)
if ! { cat scripts/check-host.sh; bundle; } | on_host start "$run" "$sha" "$base" "$origin" "$mode" "${parts[@]}" |
     tee -a "$started" | show; then
  if [ "$host" != local ] && ! tr -d '\r' < "$started" | grep -q -x "@@ibis-check $run started"; then
    echo "Could not reach $host to check: ${parts[*]}"
    exit 3
  fi
fi
# A dropped connection resumes from the last byte received; the run goes on regardless.
drops=0
until [ "$host" = local ] || tr -d '\r' < "$copy" | grep -q -x "@@ibis-check $run end"; do
  if cat scripts/check-host.sh | on_host follow "$run" "$(wc -c < "$copy" | tr -d ' ')" | tee -a "$copy" | show; then
    drops=0
  else
    drops=$((drops + 1))
    grep -q "^@@ibis-check $run lost" "$copy" && { echo "$host lost the run's log."; exit 1; }
    [ "$drops" -lt 4 ] || { echo "Lost $host while it checked: ${parts[*]}"; exit 3; }
    echo "The connection to $host dropped; reconnecting."
    sleep "$((drops * 5))"
  fi
done

marker() { cat "$started" "$copy" | tr -d '\r' | sed -n "s/^@@ibis-check $run //p"; }
reported=$(marker | sed -n 's/^system //p' | head -n 1)
case "$reported" in MINGW*|MSYS*|CYGWIN*) reported=Windows;; esac
if marker | grep -q '^unusable '; then exit 3; fi
[ "$reported" = "$system" ] || { echo "$host runs ${reported:-an unknown system}, not $system."; exit 1; }
mkdir -p "$(dirname "$records")"
status=0 passed=()
for part in "${parts[@]}"; do
  if marker | grep -q -x "part $part pass"; then
    printf '%s %s %s %s\n' "$base" "$system" "$host" "$part" >> "$records"
    passed+=("$part")
  elif ! marker | grep -q "^part $part missing "; then
    status=1
  fi
done
if [ "$status" = 0 ] && ! marker | grep -q -x end; then status=1; fi
[ "${#passed[@]}" -eq 0 ] || echo "Passed on $host ($system): ${passed[*]}"
[ "$status" = 0 ] || echo "Failed on $host ($system)."
exit "$status"
