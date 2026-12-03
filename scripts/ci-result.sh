#!/usr/bin/env bash
# Required merge and publication result. Planned jobs (scripts/ci-plan.mjs) pass as
# selected-and-succeeded or not-selected-and-skipped; a selected job that was
# skipped, cancelled or failed, or an unreadable plan, never passes.
set -euo pipefail
echo "Results: $RESULTS; planned: $SELECTED; workspace: $WORKSPACE; qualification: $QUALIFICATION"
[ "$RESULTS" = 'success success success' ] || { echo '::error::A CI job did not pass.'; exit 1; }
read -r -a planned <<< "$SELECTED"
[ "${#planned[@]}" = 5 ] || { echo '::error::Expected five planned jobs.'; exit 1; }
for entry in "${planned[@]}"; do
  case "$EVENT:${entry#*:}" in
    *:true:success|pull_request:false:skipped|merge_group:false:skipped|push:false:skipped) ;;
    *) echo "::error::Planned job ${entry%%:*} is ${entry#*:} (selected:result)."; exit 1;;
  esac
done
case "${planned[*]%%:*}" in "rust pictures csl release interface") ;; *) echo '::error::Unexpected planned jobs.'; exit 1;; esac
case "$EVENT:${planned[3]}" in
  pull_request:release:false:skipped|merge_group:release:false:skipped|push:release:"$WORKSPACE":*|schedule:release:true:success|workflow_dispatch:release:true:success) ;;
  *) echo '::error::Release qualification does not match the event and workspace.'; exit 1;;
esac
case "$WORKSPACE:${planned[0]}" in
  false:*|true:rust:true:success) ;;
  *) echo '::error::Expected a workspace selection consistent with Rust.'; exit 1;;
esac
case "${planned[4]}:${planned[0]}" in
  interface:false:skipped:*|interface:true:success:rust:true:success) ;;
  *) echo '::error::Expected the interface selection to agree with Rust.'; exit 1;;
esac
case "$EVENT" in
  pull_request|merge_group|push) expected='skipped skipped';;
  schedule|workflow_dispatch) expected='success success';;
  *) echo '::error::Unexpected CI event.'; exit 1;;
esac
if [ "$expected" = "success success" ] && [ "$WORKSPACE" != true ]; then
  echo '::error::Expected workspace checks for qualification.'
  exit 1
fi
[ "$QUALIFICATION" = "$expected" ] || { echo "::error::Expected qualification '$expected'."; exit 1; }
