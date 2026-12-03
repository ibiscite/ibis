#!/usr/bin/env bash
# Install CI's Ubuntu packages for the desktop runner, the web container or the
# installed-package journey (install-and-start.sh), whose package brings the rest.
set -euo pipefail
# Bound hung mirrors while allowing slow downloads to finish.
apt=(timeout 15m apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)

profile=${1:-}
if [ "$profile" = cache-key ] || [ "$profile" = list ]; then profile=${2:-}; fi
case $profile in
  desktop)
    packages=(libwebkit2gtk-4.1-dev librsvg2-dev librsvg2-bin fonts-inter libsoup-3.0-dev libjavascriptcoregtk-4.1-dev patchelf xvfb xauth imagemagick fonts-noto-core fonts-noto-cjk xdotool x11-utils openbox xterm python3-pyatspi xclip at-spi2-core iproute2 lsof)
    ;;
  web) packages=(python3-yaml) ;;
  installed) packages=(xvfb xauth xdotool x11-utils openbox xterm python3-pyatspi xclip at-spi2-core fonts-noto-core fonts-noto-cjk) ;;
  *) echo 'Usage: ci-ubuntu-deps.sh [cache-key|list] desktop|web|installed' >&2; exit 2 ;;
esac
# The same packages for a Linux session outside CI (scripts/cloud-setup.sh).
if [ "$1" = list ]; then printf '%s\n' "${packages[@]}"; exit 0; fi
# The cache is stable across runs and changes exactly with this profile's list.
if [ "$1" = cache-key ]; then
  printf '%s\n' "${packages[@]}" | sha256sum | awk '{ print "key=" $1 }'
  exit 0
fi
if [ "$profile" = web ] && python3 -c 'import yaml' 2>/dev/null; then exit 0; fi
sources=${2:-/etc/apt/sources.list.d/ubuntu.sources}
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
# Container images otherwise delete downloaded .debs in post-invoke hooks,
# even when Keep-Downloaded-Packages is true. Override only for these commands.
cat > "$scratch/keep-downloads.conf" <<'EOF'
#clear DPkg::Post-Invoke;
#clear APT::Update::Post-Invoke;
APT::Keep-Downloaded-Packages "true";
Binary::apt::APT::Keep-Downloaded-Packages "true";
EOF
apt+=(-c "$scratch/keep-downloads.conf")
cp "$sources" "$scratch/ubuntu.sources"
if ! grep -q '^URIs:' "$scratch/ubuntu.sources"; then
  echo 'Expected the Ubuntu archive in the sources.' >&2
  exit 1
fi
case $1 in
  desktop | installed)
    # Keep the hosted runner's Azure-first order and its fallback mirrors.
    apt=(sudo "${apt[@]}")
    ;;
  web)
    # Give the pinned container the runner's Azure archive as well. Retain
    # Ubuntu's suites and keyrings.
    sed -i.orig 's|^URIs: http://archive\.ubuntu\.com/ubuntu/*$|URIs: http://azure.archive.ubuntu.com/ubuntu/|' "$scratch/ubuntu.sources"
    if cmp -s "$scratch/ubuntu.sources.orig" "$scratch/ubuntu.sources"; then
      echo 'Expected Ubuntu archive missing from the web container sources.' >&2
      exit 1
    fi
    ;;
esac
apt+=(-o "Dir::Etc::sourcelist=$scratch/ubuntu.sources" -o Dir::Etc::sourceparts=-)

# A mirror caught mid-sync usually recovers within a minute, so a failed
# refresh or install gets one more attempt. A second failure is infrastructure
# (exit 75), never a passing check.
for attempt in 1 2; do
  if ! "${apt[@]}" -o APT::Update::Error-Mode=any update; then
    failure='Ubuntu mirror/index refresh failed.'
  elif ! "${apt[@]}" install -y --no-install-recommends "${packages[@]}"; then
    failure='Ubuntu package provisioning failed.'
  else
    exit 0
  fi
  [ "$attempt" = 2 ] || { echo "::warning title=Infrastructure::$failure Retrying in a minute." >&2; sleep 60; }
done
echo "::error title=Infrastructure::$failure" >&2
exit 75
