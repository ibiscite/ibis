#!/usr/bin/env bash
# Keep one issue per daily check on main: TITLE names it, SUBJECT says what was
# checked (a source commit, or the Nightly a qualification installed). The
# installed macOS budget (MACOS_BUDGET), when the check samples one, goes in the
# step summary and the issue. A first attempt that only lost runners reports
# nothing: retry-lost-runners.yml reruns it once and that attempt reports.
# A later passing push to main closes the push issue.
set -euo pipefail
[ "${REF:-}" = refs/heads/main ] || exit 0
case ${EVENT:-} in push | schedule | workflow_dispatch) ;; *) exit 0 ;; esac
: "${TITLE:?}" "${SUBJECT:?}"
budget=
if [ -n "${MACOS_BUDGET+set}" ]; then
  budget=$(printf '### Installed macOS nightly budget (report only)\n\n%s\n' "${MACOS_BUDGET:-Unavailable (the installed macOS job did not publish a sample).}")
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then printf '%s\n' "$budget" >> "$GITHUB_STEP_SUMMARY"; fi
fi
if [ "${RESULT:-}" = success ]; then
  [ "$EVENT" = push ] || exit 0
  # A passing push closes its open issue only when it contains the commit that
  # failed: runs on main overlap, so an older commit can finish last.
  read -r number failed <<< "$(TITLE=$TITLE gh issue list --repo "$GITHUB_REPOSITORY" --state open --limit 1000 --json number,title,body \
    --jq 'map(select(.title == env.TITLE)) | .[0] // empty | [.number, ((.body | capture("(?<sha>[0-9a-f]{40})").sha) // "")] | @tsv')"
  [ -n "$number" ] && [ -n "$failed" ] || exit 0
  [[ $GITHUB_SHA =~ ^[0-9a-f]{40}$ ]] || { echo 'GITHUB_SHA is not a commit.'; exit 1; }
  case $(gh api "repos/$GITHUB_REPOSITORY/compare/$failed...$GITHUB_SHA" --jq .status) in
    identical | ahead) gh issue close "$number" --repo "$GITHUB_REPOSITORY" --comment "Commit $GITHUB_SHA passed on main ([run]($RUN_URL))." ;;
  esac
  exit 0
fi
if [ "${GITHUB_RUN_ATTEMPT:-1}" = 1 ]; then
  read -r verdict _ <<< "$(RUN_ID=$GITHUB_RUN_ID ATTEMPT=1 REPO=$GITHUB_REPOSITORY bash "$(dirname "$0")/ci-lost-runner.sh")"
  if [ "$verdict" = retry ]; then
    echo 'A runner was lost; the retried attempt reports.'
    exit 0
  fi
fi
number=$(TITLE=$TITLE gh issue list --repo "$GITHUB_REPOSITORY" --state all --limit 1000 --json number,title --jq 'map(select(.title == env.TITLE)) | .[0].number // empty')
body=$(mktemp)
trap 'rm -f -- "$body"' EXIT
printf '%s did not pass on main. Review the failed or unavailable checks in the [run](%s).\n' "$SUBJECT" "$RUN_URL" > "$body"
if [ -n "$budget" ]; then printf '\n%s\n' "$budget" >> "$body"; fi
if [ -n "$number" ]; then
  gh issue edit "$number" --repo "$GITHUB_REPOSITORY" --body-file "$body"
  gh issue reopen "$number" --repo "$GITHUB_REPOSITORY"
else
  gh issue create --repo "$GITHUB_REPOSITORY" --title "$TITLE" --body-file "$body"
fi
