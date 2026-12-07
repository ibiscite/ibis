#!/usr/bin/env bash
# Split time-dependent advisory results from the dependency policy's fixed rules.
set -euo pipefail
case ${1:-} in
  policy)
    blocking=true
    case ${EVENT:-} in
      push|pull_request|merge_group)
        # Compare both Cargo workspaces against the pull request, merge group or main push base.
        # No rename detection: removing a manifest counts as a change too.
        if [[ ${REF:-} == refs/tags/* ]]; then echo "blocking=true"; exit 0; fi
        range="${BASE_SHA:-}..${HEAD_SHA:-}"
        if [[ ${BASE_SHA:-} =~ ^[0-9a-f]{40}$ && ${HEAD_SHA:-} =~ ^[0-9a-f]{40}$ ]] &&
          files=$(git diff --name-only --no-renames "$range" -- '**/Cargo.toml' Cargo.toml '**/Cargo.lock' Cargo.lock deny.toml); then
          if [ -z "$files" ]; then blocking=false; fi
        else
          echo '::warning::Dependency changes could not be read; advisories remain blocking.' >&2
        fi
        ;;
      *)
        # Release publication and the weekly check enforce the full policy.
        if [[ ${REF:-} != refs/tags/* && ${EVENT:-} != release ]] &&
          ! { [ "${EVENT:-}" = schedule ] && [ "${SCHEDULE:-}" = '43 5 * * 1' ]; }; then
          blocking=false
        fi
        ;;
    esac
    echo "blocking=$blocking"
    ;;
  report)
    case ${OUTCOME:-} in
      success) exit 0 ;;
      failure) ;;
      *) echo '::error::Missing advisory check result.'; exit 1 ;;
    esac
    echo '::warning::RustSec advisory check failed; see the advisory step for the report.'
    if [ "${BLOCKING:-true}" != false ]; then exit 1; fi
    ;;
  *) echo 'Usage: ci-advisories.sh policy|report' >&2; exit 2 ;;
esac
