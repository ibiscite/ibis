#!/usr/bin/env bash
# Runs local checks and pushes before requesting squash auto-merge.
set -euo pipefail
if [ "${1:-}" = start ] || [ "${1:-}" = end ]; then
  action=$1 name=${2:-} issue=${3:-}
  if [ "$#" -lt 2 ] || { [ "$action" = start ] && [ "$#" -gt 3 ]; } || { [ "$action" = end ] && [ "$#" -ne 2 ]; }; then
    echo 'Usage: land.sh start NAME [ISSUE] | end NAME | end --merged'; exit 2
  fi
  valid_name() { [[ "$1" =~ ^[a-z0-9]+(-[a-z0-9]+)*$ && "$1" != main ]]; }
  bulk=false
  if [ "$action:$name" = end:--merged ]; then bulk=true
  elif [ "$action" = start ]; then
    valid_name "$name" || { echo 'NAME must be lowercase letters or digits separated by hyphens, and not main.'; exit 2; }
  elif [[ -z "$name" || "$name" = main || "$name" = -* ]] || ! git check-ref-format "refs/heads/$name"; then
    echo 'NAME must be a local branch name other than main.'; exit 2
  fi
  [[ -z "$issue" || "$issue" =~ ^[0-9]+$ ]] || { echo 'ISSUE must be a number.'; exit 2; }
  # Git lists the primary checkout first, even when invoked from a linked worktree.
  checkouts=()
  branches=()
  locked=()
  while IFS= read -r -d '' field; do
    case "$field" in
      'worktree '*) checkouts+=("${field#worktree }"); branches+=(''); locked+=(false);;
      'branch refs/heads/'*) branches[${#checkouts[@]}-1]=${field#branch refs/heads/};;
      locked|locked\ *) locked[${#checkouts[@]}-1]=true;;
    esac
  done < <(git worktree list --porcelain -z)
  root=${checkouts[0]:?Git reported no primary checkout}
  # Managed worktrees live inside the primary checkout, ignored by Git.
  managed="$root/.worktrees"
  if [ "$action" = start ]; then
    title="chore: ${name//-/ }"
    node "$root/scripts/pr-lint.mjs" --title "$title" --branch "$name"
    git fetch -q origin main
    worktree="$managed/$name"
    git worktree add -b "$name" "$worktree" origin/main
    (cd "$worktree"; git commit --allow-empty -s -m "$title"; git push -u origin "$name")
    body='Handoff: implement the change; next run the focused check; blockers: none.'
    [ -z "$issue" ] || body=$(printf 'Closes #%s\n\n%s' "$issue" "$body")
    gh pr create --draft --base main --head "$name" --title "$title" --body "$body"
    exit
  fi

  cd -- "$root"
  clean_worktree() {
    local worktree=$1 name=$2 git_dir state status
    if [ -e "$worktree/.local" ] || [ -L "$worktree/.local" ]; then
      printf 'Preserving %s because .local exists.\n' "$name" >&2
      return 1
    fi
    git_dir=$(git -C "$worktree" rev-parse --absolute-git-dir) || return 2
    for state in MERGE_HEAD REBASE_HEAD CHERRY_PICK_HEAD REVERT_HEAD BISECT_LOG rebase-apply rebase-merge sequencer; do
      if [ -e "$git_dir/$state" ]; then
        printf 'Preserving %s because a Git operation is in progress.\n' "$name" >&2
        return 1
      fi
    done
    status=$(git -C "$worktree" status --porcelain --untracked-files=all) || return 2
    [ -z "$status" ] || { printf 'Preserving %s because it has uncommitted changes.\n' "$name" >&2; return 1; }
  }

  move_contents() (
    shopt -s dotglob nullglob
    for entry in "$1"/*; do
      [ "${entry##*/}" != .local ] || continue
      mv -n -- "$entry" "$2/" || return 1
      [ ! -e "$entry" ] && [ ! -L "$entry" ] || return 1
    done
  )

  contains_registered_worktree() {
    local worktree=$1 ancestor
    for ancestor in "${checkouts[@]}"; do
      while [[ "$ancestor" == */* ]]; do
        ancestor=${ancestor%/*}
        # Git registrations can spell a directory differently on case-insensitive filesystems.
        if [ "$ancestor" -ef "$worktree" ]; then return 0; fi
      done
    done
    return 1
  }

  discardable_contents() {
    local worktree=$1 name=$2 protected
    # A child worktree can appear after the registry snapshot, including under an ignored directory.
    protected=$(find "$worktree" -mindepth 2 \( -iname .git -o -iname .local \) -print -quit) || return 2
    if [ -n "$protected" ]; then
      printf 'Preserving %s because it contains a nested checkout or .local data.\n' "$name" >&2
      return 1
    fi
  }

  restore_locked_checkout() {
    local worktree=$1 staging=$2 parked="$2/checkout"
    mkdir -p -- "$parked" &&
      move_contents "$staging/files" "$parked" &&
      git worktree unlock -- "$parked" &&
      git worktree move -- "$parked" "$worktree" &&
      rmdir "$staging/files" "$staging"
  }

  retire() {
    local worktree=$1 name=$2 fallback=$3 ref="refs/heads/$2" current head filter merged staging parked other
    if contains_registered_worktree "$worktree"; then
      printf 'Preserving %s because it contains a registered worktree.\n' "$name" >&2
      return 1
    fi
    clean_worktree "$worktree" "$name" || return "$?"
    current=$(git -C "$worktree" symbolic-ref --quiet HEAD) || return 2
    head=$(git -C "$worktree" rev-parse HEAD) || return 2
    if [ "$current" = "$ref" ]; then
      for other in "${!checkouts[@]}"; do
        if [ "${branches[$other]}" = "$name" ] && ! [ "${checkouts[$other]}" -ef "$worktree" ]; then
          printf 'Preserving %s because its branch is checked out in another worktree.\n' "$name" >&2
          return 1
        fi
      done
      filter=".[] | select(.headRefOid == \"$head\") | .headRefOid"
    elif [ "$fallback" = true ] && [ "$current" = refs/heads/main ] && ! git show-ref --verify --quiet "$ref"; then
      # gh --delete-branch may already have checked out main and deleted the branch.
      filter='.[0].headRefOid // empty'
    else
      printf 'Preserving %s because its worktree has branch %s.\n' "$name" "${current#refs/heads/}" >&2
      return 1
    fi
    merged=$(gh pr list --head "$name" --base main --state merged --json headRefOid --jq "$filter") || return 2
    [ -n "$merged" ] || { printf 'Preserving %s because its head has no merged PR.\n' "$name" >&2; return 1; }
    # Stage beside the registered path so moving the checkout stays on its filesystem.
    staging=$(mktemp -d "${worktree%/*}/.retire-${name##*/}.XXXXXX") || return 2
    parked="$staging/checkout"
    mkdir "$staging/files" || return 2
    if ! git worktree move -- "$worktree" "$parked"; then
      rmdir "$staging/files" "$staging"
      return 2
    fi
    # Keep the branch claimed until deletion, even if Git prunes worktrees while
    # the parked directory is absent.
    if ! git worktree lock --reason 'Retiring merged worktree' -- "$parked"; then
      if git worktree move -- "$parked" "$worktree"; then
        rmdir "$staging/files" "$staging"
      else
        printf 'Preserving files for %s in %s.\n' "$name" "$staging" >&2
      fi
      return 2
    fi
    # An atomic rmdir refuses local data even if it arrived after the last check.
    if ! { move_contents "$parked" "$staging/files" &&
           clean_worktree "$staging/files" "$name" &&
           [ "$(git -C "$staging/files" symbolic-ref --quiet HEAD)" = "$current" ] &&
           [ "$(git -C "$staging/files" rev-parse HEAD)" = "$head" ] &&
           discardable_contents "$staging/files" "$name" &&
           rmdir "$parked"; }; then
      if restore_locked_checkout "$worktree" "$staging"; then
        printf 'Preserving %s because the worktree changed during cleanup.\n' "$name" >&2
        return 1
      fi
      printf 'Preserving files for %s in %s.\n' "$name" "$staging" >&2
      return 2
    fi
    if [ "$current" = "$ref" ] && ! git update-ref --no-deref -d "$ref" "$head"; then
      if restore_locked_checkout "$worktree" "$staging"; then
        printf 'Preserving %s because its branch changed during cleanup.\n' "$name" >&2
      else
        printf 'Preserving files for %s in %s.\n' "$name" "$staging" >&2
      fi
      return 2
    fi
    if ! git worktree unlock -- "$parked" || ! git worktree remove -- "$parked"; then
      # Restore the ref only if nobody has created it since deletion.
      if [ "$current" = "$ref" ]; then git update-ref --no-deref "$ref" "$head" "" || :; fi
      printf 'Preserving files for %s in %s.\n' "$name" "$staging" >&2
      return 2
    fi
    rm -r -- "$staging/files" && rmdir "$staging" || return 2
    printf 'Retired %s.\n' "$name"
  }

  found=false result=0
  for index in "${!checkouts[@]}"; do
    [ "$index" -ne 0 ] || continue
    worktree=${checkouts[$index]} candidate=${branches[$index]} fallback=false
    [ -d "$worktree" ] && [ ! -L "$worktree" ] || continue
    if [ "$bulk" = false ] && [ "$candidate" = main ] && valid_name "$name" &&
       [ "${worktree##*/}" = "$name" ] && [ "${worktree%/*}" -ef "$managed" ] &&
       ! git show-ref --verify --quiet "refs/heads/$name"; then
      candidate=$name fallback=true
    fi
    [[ -n "$candidate" && "$candidate" != main && "$candidate" != -* ]] || continue
    [ "$bulk" = true ] || [ "$candidate" = "$name" ] || continue
    found=true
    if [ "${locked[$index]}" = true ]; then
      printf 'Preserving %s because its worktree is locked.\n' "$candidate" >&2
      [ "$bulk" = true ] || exit 1
      continue
    fi
    if retire "$worktree" "$candidate" "$fallback"; then continue; else status=$?; fi
    if [ "$bulk" = false ]; then exit "$status"; fi
    if [ "$status" -ne 1 ]; then result=$status; fi
  done
  [ "$bulk" = true ] || [ "$found" = true ] || { echo 'Worktree not found.'; exit 1; }
  exit "$result"
fi
title_arg='' body_file=''
source "$(dirname "${BASH_SOURCE[0]}")/ci-checked-head.sh"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --title|--body-file)
      [ "$#" -ge 2 ] || { echo "Missing value for $1"; exit 2; }
      if [ "$1" = --title ]; then title_arg=$2; else body_file=$2; fi
      shift 2;;
    *) echo 'Usage: bash scripts/land.sh [--title TITLE] [--body-file FILE]'; exit 2;;
  esac
done
branch=$(git rev-parse --abbrev-ref HEAD)
[ "$branch" != main ] && [ "$branch" != HEAD ] || { echo 'Land a named branch, not main or detached HEAD.'; exit 2; }
working_tree_clean || { echo 'A clean HEAD is required: commit or remove outstanding work, then rerun.'; exit 2; }
sha=$(git rev-parse HEAD)
unchanged() {
  if [ "$(git rev-parse HEAD)" = "$sha" ] && [ "$(git rev-parse --abbrev-ref HEAD)" = "$branch" ] && working_tree_clean; then return; fi
  echo 'HEAD or working files changed during landing. Rerun on a clean commit.'; return 1
}
[ "$(gh api user --jq .login)" = diyanko ] || { echo "Landing requires the maintainer's GitHub account."; exit 1; }
repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
pr=$(gh pr list --repo "$repo" --head "$branch" --base main --state open --json number,author,isCrossRepository,isDraft \
  --jq '.[0] | if . == null then empty else [.number, .author.login, .isCrossRepository, .isDraft] | @tsv end')
number='' draft=false
if [ -n "$pr" ]; then
  read -r number author fork draft <<< "$pr"
  case "$author:$fork" in
    diyanko:false|'ibis-release[bot]:false') ;;
    *) echo "Only the maintainer's or release app's in-repository PR can land."; exit 1;;
  esac
fi
git fetch -q origin main
commit=$(git rev-list --reverse --no-merges "origin/main..$sha" | sed -n '1p')
[ -n "$commit" ] || { echo 'No non-merge commits to land.'; exit 2; }
title=${title_arg:-$(git show -s --format=%s "$commit")}
if [ -n "$number" ]; then title=$(gh pr view "$number" --repo "$repo" --json title --jq .title); fi
node scripts/pr-lint.mjs --title "$title" --branch "$branch" --base origin/main
# While main's latest finished push CI failed, only a fix or a revert lands. An unreadable state does not block.
red=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?branch=main&event=push&status=completed&per_page=1" \
  --jq '.workflow_runs[0] | select(.conclusion == "failure" or .conclusion == "timed_out") | .html_url') || red=''
repair='^(fix|revert)[(!:]|^Revert "'
if [ -n "$red" ] && ! [[ "$title" =~ $repair ]]; then
  echo "Main is red ($red): only a fix or revert title lands until it is green."; exit 1
fi
root=$(git rev-parse --show-toplevel)
export CARGO_TARGET_DIR="$root/target"
export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-0}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
# Empty values override wrappers set in Cargo's config too.
export RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER=''
# The same checks CI selects for this branch (scripts/check.sh).
if checked_key=$(checked_gate_key) && checked_file=$(checked_gate_file) &&
   [ -f "$checked_file" ] && [ "$(cat -- "$checked_file")" = "$checked_key" ]; then
  printf 'Local checks already passed at %s.\n' "$sha"
else
  bash "$root/scripts/check.sh"
fi
unchanged
git push -q -u origin "$sha:refs/heads/$branch"
body=$(mktemp)
trap 'rm -f -- "$body"' EXIT
if [ -n "$number" ]; then
  gh pr view "$number" --repo "$repo" --json body --jq .body > "$body"
elif [ -n "$body_file" ]; then cp "$body_file" "$body"
else git show -s --format=%b "$commit" > "$body"
fi
trailers=$(git log --format='%(trailers:key=Signed-off-by,key=Assisted-by,only,unfold)' "origin/main..$sha" | awk 'NF && !seen[$0]++')
trailer_args=(--if-exists addIfDifferent)
while IFS= read -r trailer; do
  [ -z "$trailer" ] || trailer_args+=(--trailer "$trailer")
done <<< "$trailers"
body_text=$(git interpret-trailers "${trailer_args[@]}" < "$body")
printf '%s\n' "$body_text" > "$body"
if [ -z "$number" ]; then
  url=$(gh pr create --repo "$repo" --base main --head "$branch" --title "$title" --body-file "$body")
  number=$url
fi
# The push can reach the branch before GitHub updates the PR's cached head.
confirm_pr_head() {
  local attempt pr_head published
  for attempt in 1 2 3 4 5 6; do
    pr_head=$(gh pr view "$number" --repo "$repo" --json headRefOid --jq .headRefOid) || return 1
    if [ "$pr_head" = "$sha" ]; then return 0; fi
    [ "$attempt" -lt 6 ] || return 1
    published=$(git ls-remote --exit-code origin "refs/heads/$branch") || return 1
    [ "$published" = "$sha"$'\t'"refs/heads/$branch" ] || return 1
    sleep 1 || return 1
  done
}
confirm_pr_head || { echo 'PR head moved; rerun.'; exit 1; }
unchanged
if [ "$draft" = true ]; then gh pr ready "$number" --repo "$repo"; fi
requires_review() {
  case "$1" in
    # Repository automation and the tools that control CI, landing, or releases.
    # Add new helpers here when a guarded script starts depending on them.
    .github/*|\
    release-please-config.json|.release-please-manifest.json|version.txt|\
    scripts/ci-*|scripts/check.sh|scripts/check-agent-identity.mjs|scripts/test_workflow_policy.py|\
    scripts/land.sh|scripts/land.test.mjs|scripts/pr-lint.mjs|scripts/inflight.mjs|\
    scripts/build-cli.sh|scripts/build-msix.ps1|scripts/build-web.sh|scripts/build-windows-packages.sh|\
    scripts/capture-picker.sh|scripts/capture-picker.ps1|scripts/check-offline.py|scripts/check-offline.ps1|\
    scripts/check-offline.tests.ps1|scripts/collect-packages.sh|scripts/contract-compat.mjs|\
    scripts/install-and-start.sh|scripts/keep-previous-nightly.sh|scripts/macos-sign*.sh|\
    scripts/native-macos.sh|scripts/native-macos-dmg.sh|\
    scripts/native-macos-dmg/FinderLayout.dsstore|scripts/native-macos-dmg/Background.tiff|\
    scripts/native-macos-watchdog.py|scripts/nix-pnpm-hash.mjs|\
    scripts/publication-guard.mjs|scripts/publish-*.sh|scripts/release-*.mjs|scripts/real-zotero.sh|\
    scripts/sbom.py|scripts/sign-*.sh|scripts/sign-sparkle-nightly.mjs|scripts/sparkle.sh|\
    scripts/smoke-native.py|scripts/hands-on-macos.sh|scripts/macos-journey.swift|scripts/macos-nightly-budget.swift|\
    scripts/native_evidence.*|scripts/native_test_settings.py|scripts/stays-up.py|scripts/style-sweep.mjs|\
    scripts/syntax-tools.mjs|scripts/test-msix.ps1|scripts/third-party-notices.py|scripts/licences/*|\
    scripts/update-e2e.py|scripts/update-feed.mjs|scripts/update-gtk-probe.*|scripts/mac-update-e2e.*|\
    scripts/update-test-decision.sh|scripts/verify-packages.py|scripts/verify-sboms.sh|scripts/windows-journey.ps1) return 0;;

    # Dependency and build inputs used by CI and release builds.
    .cargo/config.toml|deny.toml|rust-toolchain.toml|Cargo.toml|*/Cargo.toml|\
    Cargo.lock|*/Cargo.lock|apps/desktop/package.json|apps/desktop/pnpm-lock.yaml|\
    flake.nix|nix/*|apps/desktop/src-tauri/build.rs) return 0;;

    # Signing, publication, bundle permissions, and update configuration.
    native/windows/package/README.md|native/linux/deb/README.md) return 1;;
    native/windows/package/*|native/linux/deb/*|native/windows/IbisPicker/*.csproj|\
    native/windows/IbisPicker/app.manifest|native/linux/*.desktop|apps/desktop/src-tauri/*.desktop|\
    apps/desktop/src-tauri/capabilities/*|apps/desktop/src-tauri/permissions/*|\
    apps/desktop/src-tauri/packaging/*|apps/desktop/src-tauri/tauri.*|\
    apps/desktop/src-tauri/Info.plist|apps/desktop/src-tauri/*.entitlements|\
    native/macos/Package.swift|native/macos/Package.resolved|native/macos/*.entitlements|\
    native/macos/Info.plist|native/macos/*/Info.plist|native/macos/NightlyUpdate.plist|\
    native/macos/*/NightlyUpdater.swift|native/macos/*/AppUpdates.swift|native/macos/*/UpdateRelaunch.swift|\
    apps/desktop/src-tauri/src/updater.rs|apps/desktop/src-tauri/src/updater/*) return 0;;

    # The authenticated local transport, native permissions, and citation delivery.
    crates/ibis-cli/src/daemon.rs|crates/ibis-cli/src/daemon/*|crates/ibis-cli/src/toggle.rs|\
    crates/ibis-os/src/toggle.rs|native/macos/*/DaemonSocket.swift|native/macos/*/OpeningToggle.swift|\
    crates/ibis-core/src/destination/*|crates/ibis-core/src/contract/citation.rs|crates/ibis-core/src/contract/picker.rs|\
    crates/ibis-engine/src/delivered.rs|crates/ibis-engine/src/delivered/*|\
    crates/ibis-engine/src/grants.rs|crates/ibis-engine/src/grants/*|\
    crates/ibis-engine/src/citations.rs|crates/ibis-engine/src/service/sources.rs|\
    crates/ibis-engine/src/app_context/project.rs|\
    crates/ibis-engine/src/settings.rs|crates/ibis-engine/src/settings/native.rs|\
    crates/ibis-native/src/paste.rs|crates/ibis-native/src/paste/*|\
    crates/ibis-native/src/site.rs|crates/ibis-native/src/site/*|crates/ibis-native/src/shortcut_portal.rs|\
    crates/ibis-native-ffi/src/*|native/macos/Sources/CIbisNative/*|\
    native/macos/*/PermissionHelper.swift|native/macos/*/AccessibilityWindow.swift|native/macos/*/LoginItem.swift|\
    apps/desktop/src-tauri/src/paste/*|apps/desktop/src-tauri/src/delivery.rs|\
    apps/desktop/src-tauri/src/copy.rs|apps/desktop/src-tauri/src/copy/*|\
    apps/desktop/src-tauri/src/destination.rs|apps/desktop/src-tauri/src/destination/*|\
    apps/desktop/src-tauri/src/notice.rs|apps/desktop/src-tauri/src/app_context.rs|\
    apps/desktop/src-tauri/src/project.rs|\
    apps/desktop/src-tauri/src/editor_endpoint.rs|apps/desktop/src-tauri/src/instance.rs|\
    apps/desktop/src-tauri/src/picker/layout.rs|apps/desktop/src-tauri/src/picker/x11_focus.rs|\
    apps/desktop/src-tauri/src/login_item.rs|apps/desktop/src-tauri/src/login_item/*|\
    apps/desktop/src-tauri/src/placement/macos.rs|apps/desktop/src-tauri/src/placement/linux.rs|\
    apps/desktop/src-tauri/src/placement/windows.rs|\
    apps/desktop/src-tauri/src/preferences.rs|apps/desktop/src-tauri/src/settings_window.rs|\
    apps/desktop/src/features/picker/session.ts|apps/desktop/src/features/picker/sessionController.ts|\
    apps/desktop/src/features/picker/destination.ts|apps/desktop/src/features/picker/usePickerDelights.ts|\
    apps/desktop/src-tauri/src/main.rs|native/linux/src/shortcut.rs) return 0;;

    # Keep mixed files guarded until their delivery and permission code moves out.
    crates/ibis-engine/src/picker.rs|\
    native/macos/*/IbisApplication.swift|native/macos/*/PickerStore.swift|native/macos/*/PickerPanel.swift|\
    native/macos/*/EngineClient.swift|native/macos/*/SettingsWindow.swift|\
    native/linux/src/main.rs|native/linux/src/engine.rs|\
    native/windows/IbisPicker/PickerEngine.cs|native/windows/IbisPicker/PickerWindow.xaml.cs) return 0;;
    *) return 1;;
  esac
}
changed=$(mktemp)
trap 'rm -f -- "$body" "$changed"' EXIT
git diff --no-renames --name-only -z "origin/main...$sha" > "$changed"
while IFS= read -r -d '' path; do
  requires_review "$path" || continue
  marker="Independent review: no P1 or P2 at $sha"
  if ! gh pr view "$number" --repo "$repo" --json comments \
    --jq '.comments[] | select(.author.login == "diyanko") | .body' | grep -Fx "$marker" >/dev/null; then
    echo "Guarded paths changed. A session that did not write this reviews $sha and comments \"$marker\" on the PR; then rerun."
    exit 1
  fi
  break
done < "$changed"
gh pr merge "$number" --repo "$repo" --auto --squash --body-file "$body" --match-head-commit "$sha"
printf 'Auto-merge requested for %s; it merges once the required checks pass.\n' "$number"
