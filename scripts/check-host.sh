# The machine side of scripts/check-remote.sh. That script streams this file to
# `bash -s` on the machine (over ssh, or here), followed by the commit as a
# base64 git bundle, so the machine needs no copy of the repository's scripts.
#   start RUN SHA BASE ORIGIN MODE PART...   MODE: here (foreground) or detach
#   follow RUN OFFSET                        the run's log from byte OFFSET to its end
# A run waits for a free slot: a warm checkout with its own Cargo target.
# Lines that begin with "@@ibis-check RUN" are the protocol; RUN is a fresh
# random id, so no check output can forge one.

check_root() { printf '%s\n' "${IBIS_CHECK_ROOT:-${XDG_CACHE_HOME:-$HOME/.cache}/ibis-check}"; }

host_say() { printf '@@ibis-check %s %s\n' "$IBIS_RUN" "$*"; }

host_start() {
  local run=$1 mode=$5 root dir
  root=$(check_root) dir="$(check_root)/runs/$run"
  mkdir -p "$dir" "$root/queue" "$root/slots"
  base64 -d > "$dir/bundle" || { echo 'The commit did not arrive.'; return 1; }
  # Old runs: their logs were read when they ended.
  find "$root/runs" -mindepth 1 -maxdepth 1 -type d -mtime +2 -exec rm -rf {} + 2>/dev/null || true
  printf 'export PATH=%q\n' "$PATH" > "$dir/env"
  { declare -f; printf '"$@"\n'; } > "$dir/job.sh"
  case "$mode" in
    here) bash "$dir/job.sh" host_job "$@"; return;;
  esac
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
      # Windows ends every process of an ssh session with it; WMI starts this one outside it.
      local command
      command="\"$(cygpath -w /usr/bin/bash.exe)\" \"$(cygpath -w "$dir/job.sh")\" host_job"
      for arg in "$@"; do command+=" $arg"; done
      /c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -Command \
        "\$r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{CommandLine='$command'}; exit \$r.ReturnValue" \
        >/dev/null || { echo 'Windows did not start the check.'; return 1; };;
    Linux) setsid -f bash "$dir/job.sh" host_job "$@" < /dev/null > /dev/null 2>&1;;
    *) nohup bash "$dir/job.sh" host_job "$@" < /dev/null > /dev/null 2>&1 & disown;;
  esac
  IBIS_RUN=$run host_say started
}

host_follow() {
  local dir off=$2 size
  dir="$(check_root)/runs/$1"
  while :; do
    [ -f "$dir/log" ] || [ -f "$dir/env" ] || { IBIS_RUN=$1 host_say lost; return 1; }
    size=0; [ ! -f "$dir/log" ] || size=$(wc -c < "$dir/log")
    if [ "$size" -gt "$off" ]; then tail -c "+$((off + 1))" "$dir/log" | head -c "$((size - off))"; off=$size; fi
    if [ -f "$dir/done" ] && [ "$(wc -c < "$dir/log")" -eq "$off" ]; then return 0; fi
    sleep 2
  done
}

# Detached: started by host_start, writing the run's log. Waits for a slot, then
# perl takes the slot's lock and runs host_slot holding it until the run ends.
host_job() {
  local run=$1 root dir slots ahead last='' status
  root=$(check_root) dir="$(check_root)/runs/$1"
  export IBIS_RUN=$run
  # Detached runs write the log the caller follows; a run here writes to the caller too.
  if [ "$5" = here ]; then exec > >(tee -a "$dir/log") 2>&1; else exec >> "$dir/log" 2>&1; fi
  # shellcheck disable=SC1091
  . "$dir/env"
  # Machine-local setup the ssh session lacks (nvm, a Cargo env): not in the repository.
  # shellcheck disable=SC1091
  if [ -f "$root/env.sh" ]; then . "$root/env.sh"; fi
  host_say system "$(uname -s)"
  for tool in git node pnpm cargo perl; do
    command -v "$tool" >/dev/null || { host_say unusable "no $tool on $(hostname)"; host_end; return 0; }
  done
  case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) slots=1;; *) slots=2;; esac
  slots=${IBIS_CHECK_SLOTS:-$slots}
  touch "$root/queue/$run"
  find "$root/queue" -type f -mmin +360 -delete 2>/dev/null || true
  while :; do
    status=0
    perl -MFcntl=:flock -e '
      my ($root, $slots) = splice @ARGV, 0, 2; $^F = 255;
      for my $i (1 .. $slots) {
        open(my $lock, ">>", "$root/slots/$i.lock") or next;
        if (flock($lock, LOCK_EX | LOCK_NB)) { unlink "$root/queue/$ENV{IBIS_RUN}"; exec @ARGV, $i; }
      }
      exit 75' "$root" "$slots" bash "$dir/job.sh" host_slot "$@" || status=$?
    [ "$status" = 75 ] || break
    ahead=$(find "$root/queue" -type f ! -newer "$root/queue/$run" ! -name "$run" | wc -l)
    ahead=$((ahead + 0))
    [ "$ahead" = "$last" ] || echo "All $slots check slots on $(hostname) are busy; $ahead other runs wait ahead of this one."
    last=$ahead
    sleep 5
  done
  rm -f "$root/queue/$run"
  [ "$status" = 0 ] || host_say failed "the slot run stopped with status $status"
  host_end
}

host_end() { host_say end; touch "$(check_root)/runs/$IBIS_RUN/done"; }

host_clean_at() {
  [ "$(git rev-parse HEAD)" = "$1" ] && [ -z "$(git status --porcelain --untracked-files=all)" ]
}

# Runs with the slot locked. The last argument is the slot's number.
host_slot() {
  local run=$1 sha=$2 base=$3 origin=$4 root dir slot repo part missing
  shift 5
  local parts=("${@:1:$#-1}") number=${*: -1}
  root=$(check_root) dir="$(check_root)/runs/$run"
  slot="$root/slots/$number" repo="$root/slots/$number/repo"
  host_say slot "$number"
  if [ ! -d "$repo/.git" ]; then
    rm -rf "$repo"
    git clone -q -c core.autocrlf=false -c core.symlinks=true --no-checkout "$origin" "$repo" ||
      { host_say failed "could not clone $origin"; return 0; }
  fi
  cd "$repo" || return 1
  git fetch -q origin main || { host_say failed 'could not fetch main'; return 0; }
  git cat-file -e "$base^{commit}" 2>/dev/null || git fetch -q origin "$base" ||
    { host_say failed "could not fetch the merge base $base"; return 0; }
  if [ -s "$dir/bundle" ]; then
    git fetch -q "$dir/bundle" HEAD && [ "$(git rev-parse FETCH_HEAD)" = "$sha" ] ||
      { host_say failed "the bundle did not hold $sha"; return 0; }
  fi
  git cat-file -e "$sha^{commit}" 2>/dev/null || { host_say failed "$sha is not on main or in the bundle"; return 0; }
  # The merge base stands in for main, so the parts see the branch exactly as the caller does.
  git update-ref refs/remotes/origin/main "$base"
  git checkout -q -f --detach "$sha" && git clean -fdq
  host_clean_at "$sha" || { host_say failed "slot $number is not clean at $sha"; return 0; }
  # A warm target per slot; nothing from the caller's environment picks another.
  unset CARGO_INCREMENTAL RUSTFLAGS
  while IFS= read -r name; do unset "$name"; done < <(compgen -e | grep '^CARGO_PROFILE_' || true)
  export CARGO_TARGET_DIR="$slot/target" RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER=''
  [ "$(uname -s)" != Linux ] || export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
  [ "$(uname -s)" != Darwin ] || export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
  for part in "${parts[@]}"; do
    missing=$(bash scripts/check.sh --missing "$part" 2>/dev/null) || missing=''
    if [ -n "$missing" ]; then host_say part "$part" missing "$missing"; continue; fi
    if bash scripts/check.sh "$part"; then
      if host_clean_at "$sha"; then host_say part "$part" pass
      else git status --short; host_say part "$part" fail; return 0; fi
    else
      host_say part "$part" fail; return 0
    fi
  done
}

host_main() {
  local command=$1; shift
  case "$command" in
    start) host_start "$@";;
    follow) host_follow "$@";;
    *) echo "Unknown command: $command"; return 2;;
  esac
}
host_main "$@"
