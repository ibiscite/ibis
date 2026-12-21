#!/usr/bin/env bash
# Run from the repo root with the debug CLI built.
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
# Check the managed staging tree before Flatpak rewrites the exported service.
id=org.ibiscite.Ibis.Development
share="$root/app/share"
bash native/linux/search/install.sh "$share" "$id" /app/bin/ibis-gtk flatpak
grep -Fxq DefaultDisabled=true "$share/gnome-shell/search-providers/$id-search-provider.ini"
grep -Fxq X-KDE-PluginInfo-EnabledByDefault=false "$share/krunner/dbusplugins/$id.desktop"
grep -Fxq 'Exec=/app/bin/ibis-gtk --gapplication-service' "$share/dbus-1/services/$id.service"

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
test_bin=$(cargo test --locked --manifest-path native/linux/Cargo.toml --no-run --message-format=json-render-diagnostics |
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
