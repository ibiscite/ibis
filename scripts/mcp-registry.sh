#!/usr/bin/env bash
# Ibis's entry in the MCP Registry, made from the bundles of a numbered release.
#   scripts/mcp-registry.sh check VERSION DIR     # the registry's own check, lists nothing
#   scripts/mcp-registry.sh publish VERSION DIR   # list it, signed in through GitHub Actions
# DIR holds the release's ibis-mcp-*.mcpb files.
set -euo pipefail
action=$1 version=$2 bundles=$(cd "$3" && pwd)
[[ $action == check || $action == publish ]] || { echo "mcp-registry: check or publish, not $action" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
node "$root/scripts/mcpb.mjs" server "$version" "$bundles" > server.json
# Run again for a version that is listed already, there is nothing left to do.
if [[ $action == publish ]]; then
  name=$(node -p 'encodeURIComponent(JSON.parse(fs.readFileSync("server.json")).name)')
  if curl -fsSL --retry 3 -o /dev/null "https://registry.modelcontextprotocol.io/v0.1/servers/$name/versions/$version" 2>/dev/null; then
    echo "mcp-registry: $version is listed"
    exit 0
  fi
fi
tool=https://github.com/modelcontextprotocol/registry/releases/download/v1.8.21/mcp-publisher_linux_amd64.tar.gz
if ! curl -fsSL --retry 3 -o publisher.tar.gz "$tool"; then
  # The apps are fine without it. Only listing them has to wait.
  [[ $action == check ]] || exit 1
  echo "::warning::The MCP Registry's tool could not be downloaded, so the entry was not checked."
  exit 0
fi
echo "ca2e5b24e8fc2718be4bb58ab086b39b7d60c79840c24b2057bc3f36d6ab2a59  publisher.tar.gz" | sha256sum --check --quiet
tar -xzf publisher.tar.gz mcp-publisher
./mcp-publisher validate server.json
if [[ $action == publish ]]; then
  ./mcp-publisher login github-oidc
  ./mcp-publisher publish server.json
fi
