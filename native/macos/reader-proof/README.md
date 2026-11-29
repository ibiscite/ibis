# Native PDF reader proof

The native Library keeps its results and citation actions visible. **Preview Page** opens the selected passage in a companion window in the same application. With room, the reader opens beside Library. The reader is resizable, fits the whole page by default, offers Fit Width and returns focus to Library when closed. Selecting another passage clears the previous preview. The proof is a standalone executable on this branch, per [#1252](https://github.com/ibiscite/ibis/issues/1252) and [decision 0036](../../../docs/decisions/0036-reader-trust-boundary.md).

The command accepts an engine-issued attachment ID, library generation, load ID and one-based physical page. An opaque part of the attachment ID binds the match to the exact PDF bytes. The broker replies with one metadata line and the raw PDF bytes. The engine uses its existing extraction, passage matching and printed-label checks for those same bytes. The WebView receives the bytes and page information. It mounts one canvas and one selectable text layer. Real PDF.js runs in an explicit same-origin worker. The worker probe checks that fetch and WebAssembly compilation are refused before drawing.

The external viewer action belongs to [#359](https://github.com/ibiscite/ibis/issues/359). Native integration can reuse the Library's selected passage and existing citation action once the production reader and qualified viewer are available. The Windows and Linux proof can reuse the broker framing and renderer, with each platform qualifying its own WebView and native window lifecycle.

## Run with invented fixtures

From the checkout root, with Xcode, Python, Cargo and `pdfjs-dist@6.5.438` in the npm cache:

```sh
proof=$(mktemp -d /tmp/ibis-reader.XXXXXX)
source_dir="$PWD/native/macos/reader-proof"
mkdir -p "$proof/assets"
npm pack --offline --pack-destination "$proof" pdfjs-dist@6.5.438
tar -xzf "$proof/pdfjs-dist-6.5.438.tgz" -C "$proof"
cp "$source_dir"/index.html "$source_dir"/reader.css "$source_dir"/reader.mjs "$proof/assets/"
cp "$proof/package/build/pdf.mjs" "$proof/assets/"
{ cat "$proof/package/build/pdf.worker.mjs"; printf '\n'; cat "$source_dir/worker-policy.mjs"; } > "$proof/assets/worker.mjs"
python3 "$source_dir/fixtures.py" "$proof/fixtures"
export IBIS_CONFIG_DIR="$proof/config"

CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked \
  -p ibis --bin ibis -p ibis-engine --features ibis-engine/reader-preview --example reader_preview
xcrun swiftc -swift-version 5 -parse-as-library "$source_dir/Preview.swift" -o "$proof/ReaderProof"
broker="$PWD/target/debug/examples/reader_preview"
extractor="$PWD/target/debug/ibis"
library="$proof/fixtures/atlas.bib"
python3 "$source_dir/verify.py" "$broker" "$extractor" "$library"
"$proof/ReaderProof" "$broker" "$extractor" "$library" atlas 'brass lantern' "$proof/assets" --atlas
"$proof/ReaderProof" "$broker" "$extractor" "$library" atlas 'brass lantern' "$proof/assets" --live
"$proof/ReaderProof" "$broker" "$extractor" "$library" scan 'brass lantern' "$proof/assets" --scan
```

The engine check distinguishes physical pages 2 and 3 from printed pages 1 and 2, confirms the image-only page has no printed label, rejects stale IDs after the same-size artwork changes, and cancels a small read, a 48 MiB read and a stalled transfer. The native checks assert which text actually rendered, supersede a pending load, replace a visible page in the same window, and draw the image-only page. Omit the final flag to operate the native list and reader. Use `--show` with the atlas to capture the reader window. The line for physical page 3 reports its native window number for `screencapture -x -o -l WINDOW`.

Production qualification still needs macOS dataless-file suppression, screen-reader and selection checks, the post-close worker/process and memory budgets, the signed application's window/bridge isolation, and the chosen viewer's exact-page route. This proof uses only the local cached PDF.js distribution. Its Apache-2.0 license stays with that distribution.
