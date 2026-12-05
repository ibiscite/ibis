#!/usr/bin/env bash
# Required merge and publication result. Planned jobs (scripts/ci-plan.mjs) pass as
# selected-and-succeeded or not-selected-and-skipped; a selected job that was
# skipped, cancelled or failed, or an unreadable plan, never passes.
set -euo pipefail
echo "Results: $RESULTS; planned: $SELECTED; workspace: $WORKSPACE; qualification: $QUALIFICATION"
[ "$RESULTS" = 'success success success' ] || { echo '::error::A CI job did not pass.'; exit 1; }
read -r -a planned <<< "$SELECTED"
[ "${#planned[@]}" = 3 ] || { echo '::error::Expected three planned jobs.'; exit 1; }
for entry in "${planned[@]}"; do
  case "$EVENT:${entry#*:}" in
    *:true:success|pull_request:false:skipped|merge_group:false:skipped|push:false:skipped) ;;
    *) echo "::error::Planned job ${entry%%:*} is ${entry#*:} (selected:result)."; exit 1;;
  esac
done
case "${planned[*]%%:*}" in "rust csl release") ;; *) echo '::error::Unexpected planned jobs.'; exit 1;; esac
case "$EVENT:${planned[2]}" in
  pull_request:release:false:skipped|merge_group:release:"$WORKSPACE":*|push:release:"$WORKSPACE":*|schedule:release:true:success|workflow_dispatch:release:true:success) ;;
  *) echo '::error::Release qualification does not match the event and workspace.'; exit 1;;
esac
case "$WORKSPACE:${planned[0]}" in
  false:*|true:rust:true:success) ;;
  *) echo '::error::Expected a workspace selection consistent with Rust.'; exit 1;;
esac
case "$EVENT" in
  pull_request|merge_group|push) expected='skipped';;
  schedule|workflow_dispatch) expected='success';;
  *) echo '::error::Unexpected CI event.'; exit 1;;
esac
if [ "$expected" = "success" ] && [ "$WORKSPACE" != true ]; then
  echo '::error::Expected workspace checks for qualification.'
  exit 1
fi
[ "$QUALIFICATION" = "$expected" ] || { echo "::error::Expected qualification '$expected'."; exit 1; }
