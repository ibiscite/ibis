#!/usr/bin/env bash
# Prints "retry" and the ids of the lost jobs when every job that failed in one
# attempt of a run failed because GitHub never started it on a runner or lost
# the runner, and "keep" otherwise. Such a failure says nothing about the code, so that attempt is
# rerun once (retry-lost-runners.yml) and reports nothing (ci-daily-report.sh).
# Actual job failures keep the result. Result jobs and an SBOM blocked by a
# confirmed lost signer only report a dependency failure.
# REPO, RUN_ID, ATTEMPT, optional WORKFLOW_PATH; gh with actions and checks read access.
set -euo pipefail
: "${REPO:?}" "${RUN_ID:?}" "${ATTEMPT:?}"
lost='not acquired by Runner|lost communication with the server|runner has received a shutdown signal'
failed=$(gh api --paginate "repos/$REPO/actions/runs/$RUN_ID/attempts/$ATTEMPT/jobs?per_page=100" \
  --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled" or .conclusion == "timed_out") | "\(.id) \(.name)"')
lost_jobs=()
lost_signers=""
blocked_signers=""
while read -r id name; do
  [ -n "$id" ] || continue
  annotations=$(gh api --paginate "repos/$REPO/check-runs/$id/annotations?per_page=100" --jq '.[].message')
  if grep -Eq "$lost" <<< "$annotations"; then
    if [[ "${WORKFLOW_PATH:-}" == .github/workflows/preview.yml ]]; then
      case "$name" in
        'Sign (macOS (Intel))'|'Sign (macOS (Apple silicon))')
          # A signer that started may have overwritten its unsigned input.
          grep -Fq 'not acquired by Runner' <<< "$annotations" || { echo keep; exit 0; }
          lost_signers+="$name"$'\n'
          ;;
      esac
    fi
    lost_jobs+=("$id")
    continue
  fi
  if [[ "${WORKFLOW_PATH:-}" == .github/workflows/preview.yml ]]; then
    case "$name" in
      'Attest SBOMs (macOS (Intel))'|'Attest SBOMs (macOS (Apple silicon))')
        if grep -Fxq 'macOS signing ended with abandoned; its packages get no SBOM attestation.' <<< "$annotations"; then
          blocked_signers+="Sign ${name#Attest SBOMs }"$'\n'
          continue
        fi
        ;;
    esac
  fi
  [[ "$name" == *" result" ]] || { echo keep; exit 0; }
done <<< "$failed"
while IFS= read -r signer; do
  [ -n "$signer" ] || continue
  grep -Fxq "$signer" <<< "$lost_signers" || { echo keep; exit 0; }
done <<< "$blocked_signers"
if [ "${#lost_jobs[@]}" -gt 0 ]; then echo "retry ${lost_jobs[*]}"; else echo keep; fi
