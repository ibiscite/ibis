#!/usr/bin/env bash
# Assemble the allowlisted PDF renderer resources before the app is signed.
set -euo pipefail
if [[ $# != 1 || -e "$1" ]]; then
  echo 'Usage: bash native/macos/Reader/stage-assets.sh NEW-READER-RESOURCE-DIRECTORY' >&2
  exit 2
fi
destination=$1
source_dir=$(cd "$(dirname "$0")" && pwd)
read -r version sha512 < <(node -p 'const p = require(process.argv[1]); p.version + " " + p.sha512' "$source_dir/pdfjs.json")
package="pdfjs-dist-$version.tgz"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
npm pack --silent --prefer-offline --ignore-scripts --pack-destination "$scratch" "pdfjs-dist@$version" >/dev/null
(cd "$scratch" && printf '%s  %s\n' "$sha512" "$package" | shasum -a 512 --check --status)
tar -xzf "$scratch/$package" -C "$scratch" package/LICENSE package/build/pdf.mjs package/build/pdf.worker.mjs \
  package/cmaps package/standard_fonts package/wasm

upstream="$scratch/package"
mkdir -p "$destination"/{decoders,fonts,notices}
cp "$source_dir"/index.html "$source_dir"/reader.css "$source_dir"/reader.mjs "$destination/"
cp "$upstream/build/pdf.mjs" "$destination/"
node "$source_dir/prepare-worker.mjs" "$upstream/build/pdf.worker.mjs" "$source_dir/worker-policy.mjs" > "$destination/worker.mjs"
cp -R "$upstream/cmaps" "$destination/cmaps"
cp "$upstream"/standard_fonts/Foxit*.pfb "$destination/fonts/"
for decoder in jbig2 openjpeg; do
  cp "$upstream/wasm/${decoder}_nowasm_fallback.js" "$destination/decoders/"
done
cp "$upstream/LICENSE" "$destination/notices/PDF.js.txt"
cp "$upstream/standard_fonts/LICENSE_FOXIT" "$destination/notices/Foxit.txt"
for license in LICENSE_JBIG2 LICENSE_OPENJPEG LICENSE_PDFJS_JBIG2 LICENSE_PDFJS_OPENJPEG; do
  cp "$upstream/wasm/$license" "$destination/notices/$license"
done
