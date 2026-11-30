# Native PDF reader qualification

This branch stages the real native Library and bundles a private reader for qualification. **Preview Page** opens the selected passage in a resizable companion, with Fit Page and Fit Width. It opens beside Library when space is available. The status shows the physical PDF page and any verified printed label. A different search, selection, or attachment clears the previous page. Closing the Library closes its reader. The Library's **Cite Passage** action uses the captured passage and printed label.

Public engine calls return reading evidence. The private reader connection uses the local daemon's per-user socket and build handshake. A result carries the content-bound attachment and library generation. A page request receives metadata followed by its exact raw bytes. Connection close cancels the load. WKWebView receives the bytes through the reader's own origin and draws one page in an explicit worker. The worker checks that fetch and WebAssembly compilation are refused before drawing.

The original standalone [#1252](https://github.com/ibiscite/ibis/issues/1252) prototype and its replay instructions are preserved at `81757bc7`. The staging procedure below uses the real Library and the private daemon connection.

## Stage and verify with invented documents

From the checkout root, with Xcode, Python, Cargo and `pdfjs-dist@6.5.438` in the local npm cache:

```sh
CARGO_BUILD_JOBS=1 bash scripts/native-macos.sh build
stage=$(mktemp -d /tmp/ibis-library-reader.XXXXXX)
bash native/macos/reader-proof/stage.sh "$stage"
app="$stage/Ibis Reader Check.app"
export IBIS_CONFIG_DIR="$stage/profile"
python3 native/macos/reader-proof/verify-daemon.py "$app/Contents/MacOS/ibis" "$stage/fixtures/atlas.bib"
```

The daemon check reads pages 2 and 3, distinguishes printed pages 1 and 2, reads an image-only page, rejects a stale generation and cancels both an early load and a stalled 48 MiB transfer.

For a coordinated interactive test, open the staged app with a disposable profile:

```sh
open -n --env "IBIS_CONFIG_DIR=$stage/profile" "$app" --args --file "$stage/fixtures/atlas.bib" --show
```

Find Invented Field Atlas in the picker and choose **Open Library** in Actions. Search for `brass lantern` and preview the two results. Check that South Quay and its footer render while Library cites printed page 2. Change results during a load, then close the reader and confirm that Library keeps its selected passage. Close Library while the reader is open and confirm both windows close. Stop only the staged executable.

## Decoder regression

Run the bundled PDF.js worker with invented PDFs. Valid RGB images, including
a Flate image with a predictor, should decode. Images that exceed the budget
for intrinsic dimensions, wide samples or Flate output should be omitted,
including inline images and standalone JPEG 2000 masks. Every fixture should
retain its page text.

```sh
xcrun swiftc -parse-as-library native/macos/reader-proof/decoder-controls.swift -o "$stage/decoder-controls"
assets="$app/Contents/Resources/Reader"
policy=$(sed -n 's/^    static let policy = "\(.*\)"$/\1/p' native/macos/Sources/IbisNative/Library/ReaderWindow.swift)
worker_policy=$(sed -n 's/^    static let workerPolicy = "\(.*\)"$/\1/p' native/macos/Sources/IbisNative/Library/ReaderWindow.swift)
for fixture in decoder-control flate-predictor; do
  "$stage/decoder-controls" "$assets" "$stage/fixtures/$fixture.pdf" "$policy" "$worker_policy" keep
done
for fixture in jpeg-geometry jpx-geometry jpx-mask jp2-mask wide-samples flate-short flate-long flate-inline; do
  "$stage/decoder-controls" "$assets" "$stage/fixtures/$fixture.pdf" "$policy" "$worker_policy" omit
done
```

## Worker policy and 300-page close

The windowless worker check compares the actual reader policy with an open-policy control. The control uses the same worker script and invented response.

```sh
xcrun swiftc -parse-as-library native/macos/reader-proof/worker-controls.swift -o "$stage/worker-controls"
policy=$(sed -n 's/^    static let workerPolicy = "\(.*\)"$/\1/p' native/macos/Sources/IbisNative/Library/ReaderWindow.swift)
"$stage/worker-controls" native/macos/Reader/worker-policy.mjs "$policy"
```

Find **Invented Long Atlas** in Library and search for `winter beacon`. Open the
result at physical page 300 and printed page 299. Close Preview Page, check that
Library still holds its selected passage, then close Library to return Ibis to
the menu bar. Use the per-PID kernel counters in
`scripts/macos-nightly-budget.swift` to sample from immediately before closing
the reader. Include the app, its WebKit coalition, the authenticated reader
daemon PID and their children. Deduplicate shared processes. Keep the same
app and daemon alive throughout. The hidden app should reach 200 MiB within
two seconds.

At `65a189be` on macOS 27.2.1, the open reader used 183.5 MiB. Closing the reader
returned focus to Library and measured 159.9 MiB at 0.042 s. With both windows
closed and the app running in the menu bar, the total was 132.2 MiB at
0.585 s, including an attributed WebContent process. A drag through the
accessible text layer returned the exact invented sentence. VoiceOver ran
while the accessible text was present. Its starting state was restored.
Narration and worker exit were not observed independently.

The local staging procedure uses an ad hoc signature and its own bundle ID.
Ordinary installs omit the renderer and the activation marker. For the
pinned-signature run, use the artifact of the exact main commit built via
`macos_reader_qualification` with publication off. Verify the package
attestation, checksum and pinned signature before installing it in a
disposable Mac session. The signed app must carry `IbisReaderQualification`
and the renderer resources. Run the same Library journey from that installed
bundle. Live File Provider behavior, VoiceOver narration and worker exit
remain separate qualification checks. The staged PDF.js distribution carries its Apache
and BSD notices. The chosen external viewer route is owned by
[#359](https://github.com/ibiscite/ibis/issues/359).
