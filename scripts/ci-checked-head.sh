# Shared by the local gate and the landing command.
working_tree_clean() {
  local status
  status=$(git status --porcelain --untracked-files=all) || return 1
  [ -z "$status" ]
}

# The merge base selects the checks. Some of the local checks depend on the OS.
checked_gate_key() {
  local head base system
  head=$(git rev-parse --verify HEAD) || return 1
  base=$(git merge-base origin/main "$head") || return 1
  system=$(uname -s) || return 1
  printf '%s %s %s\n' "$head" "$base" "$system"
}

checked_gate_file() { git rev-parse --git-path ibis-checked-head; }
