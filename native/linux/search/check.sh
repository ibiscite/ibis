#!/usr/bin/env bash
# Run from the repo root with the debug CLI built.
set -euo pipefail
root=$(mktemp -d)
# The background Ibis outlives the check and still writes here, so it ends before its folder goes.
clear() {
  local ours
  while ours=$(grep -lsz "^HOME=$root$" /proc/[0-9]*/environ | cut -d/ -f3) || true; [ -n "$ours" ]; do
    kill $ours 2>/dev/null || true
    sleep 0.1
  done
  rm -rf "$root"
}
trap clear EXIT
touch "$root/.ibis-test-profile"
profile="$root/com.ibiscite.ibis.nightly"
mkdir -m700 "$profile" "$root/runtime"
cat >"$root/invented.bib" <<'BIB'
@book{first, title={Lantern}, author={Vale, Ada}, year={2026}}
@article{second, title={Lantern}, author={Vale, Ada}, year={2026}}
BIB
printf '{"library":{"bibtex":"%s/invented.bib"},"online_actions":false}\n' "$root" >"$profile/settings.json"
cat >"$root/walker" <<'WALKER'
#!/bin/sh
case "$1 $2" in
  "--dmenu --inputonly") echo Lantern ;;
  "--dmenu --nosearch") sed -n '2p' ;;
  *) exit 1 ;;
esac
WALKER
chmod +x "$root/walker"
test_bin=$(bash scripts/serial.sh cargo test --locked --manifest-path native/linux/Cargo.toml --no-run --message-format=json-render-diagnostics |
    python3 -c 'import json, sys
for item in map(json.loads, sys.stdin):
    if item.get("executable") and item["profile"]["test"]:
        print(item["executable"])')
ln -s "$(realpath "${CARGO_TARGET_DIR:-target}/debug/ibis")" "$root/ibis"
cp "$test_bin" "$root/check"
for pass in warm cold; do
  echo "$pass provider activation"
  env -i PATH="$root:/usr/bin:/bin" HOME="$root" XDG_RUNTIME_DIR="$root/runtime" IBIS_CONFIG_DIR="$root" LANG=C.UTF-8 IBIS_TEST_PROFILE=1 \
    "$root/check" --ignored --exact system_search::tests::providers_forward_exact_selections
done
