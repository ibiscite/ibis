#!/usr/bin/env bash
# Two changes can each pass alone and break the build together. GitHub tests a pull
# request with main as it was when its checks began. When main has moved since, this
# checks out the pull request joined with main as it is now, for one last build.
set -euo pipefail
pull=$1
tested=$(git rev-parse HEAD^1)
main=$(git ls-remote origin refs/heads/main | cut -f1)
if [[ $main == "$tested" ]]; then echo 'Main is as it was tested.'; exit; fi

for _ in {1..30}; do
  # Asking makes GitHub join them again.
  if [[ -n ${GH_TOKEN:-} ]]; then gh api "repos/$GITHUB_REPOSITORY/pulls/$pull" --jq .mergeable; fi
  git fetch -q --depth 2 origin "refs/pull/$pull/merge"
  if [[ $(git rev-parse FETCH_HEAD^1) == "$main" ]]; then joined=1; break; fi
  sleep 2
done
if [[ -z ${joined:-} ]]; then
  echo '::error::Main moved, and GitHub could not join this with it. Merge main in.'
  exit 1
fi
if git diff --quiet HEAD FETCH_HEAD -- '*.rs' '*.toml' Cargo.lock; then echo 'Main moved, but no Rust code did.'; exit; fi

echo "Main moved from ${tested:0:9} to ${main:0:9}. Building both together."
git checkout -q FETCH_HEAD
echo 'build=true' >> "${GITHUB_OUTPUT:-/dev/null}"
