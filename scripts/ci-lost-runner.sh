#!/usr/bin/env bash
# Prints "retry" when every job that failed in one attempt of a run failed
# because GitHub never started it on a runner or lost the runner, and "keep"
# otherwise. Such a failure says nothing about the code, so that attempt is
# rerun once (retry-lost-runners.yml) and reports nothing (ci-daily-report.sh).
# A job that ran and failed always keeps the result: retrying it would hide a
# flaky test. A "... result" job fails with what it needs and is not counted.
# REPO, RUN_ID, ATTEMPT; gh with actions and checks read access.
set -euo pipefail
: "${REPO:?}" "${RUN_ID:?}" "${ATTEMPT:?}"
lost='not acquired by Runner|lost communication with the server|runner has received a shutdown signal'
failed=$(gh api --paginate "repos/$REPO/actions/runs/$RUN_ID/attempts/$ATTEMPT/jobs?per_page=100" \
  --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled" or .conclusion == "timed_out") | "\(.id) \(.name)"')
verdict=keep
while read -r id name; do
  [ -n "$id" ] || continue
  if gh api "repos/$REPO/check-runs/$id/annotations" --jq '.[].message' | grep -Eq "$lost"; then
    verdict=retry
  elif [[ "$name" != *" result" ]]; then
    echo keep
    exit 0
  fi
done <<< "$failed"
echo "$verdict"
