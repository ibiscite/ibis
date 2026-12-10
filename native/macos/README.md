# Ibis for macOS (native)

The native Mac app: the picker, Settings and delivery from
[decision 0065](../../docs/decisions/0065-one-warm-engine-thin-shells.md).
It targets macOS 26 and later with Liquid Glass ([decision 0074](../../docs/decisions/0074-latest-os-first.md),
[0066](../../docs/decisions/0066-native-shells-use-system-parts.md)). Building the app bundle uses the workspace
Rust toolchain and Xcode 26 or later to extract App Intents metadata.

```sh
scripts/native-macos.sh install  # rebuild, replace /Applications/Ibis.app and open it
scripts/native-macos.sh dev      # install, then open the picker on Review.csljson
scripts/native-macos.sh shots    # build the light and dark review gallery
scripts/native-macos.sh shots --only settings-appearance-larger
scripts/native-macos.sh shots --before origin/main
scripts/native-macos.sh test
scripts/native-macos.sh run --file crates/ibis-engine/resources/samples.csljson --show
```

The interface is SwiftUI over the system's own parts, with AppKit for the
panel, its glass, native menus, the hot key and focused text fields
([decision 0066](../../docs/decisions/0066-native-shells-use-system-parts.md),
[the native recipe](../../docs/design/macos.md#the-native-recipe)).
The engine owns the picker session: the query, results, highlight, the
references added with their details, the format and the preview. Sources are
grouped by job: `App/` (launch, hot key, review states), `Engine/` (the daemon
client), `Picker/` (`PickerStore` sends intents and keeps the latest state,
`PickerCommands` the commands and native menus, `PickerPanel` the window and
keys, `PeekPanel` the Quick Look-style preview, `PickerView` draws),
`Settings/`, `Setup/` (the paste permission alert and its guide) and `Shared/` (`SystemGlass`, the
text field).

Open `target/native-macos/shots/gallery.html` to review the picker, Settings
and first run in light and dark. Each capture runs in an isolated profile
with invented data. Refer to a state by its code in review comments (for
example, P1 for the first picker state). Click an image to open the PNG or use
its caption link to jump to that image. `shots DIR` writes the gallery and
PNGs to a different folder. `--only STATE` retakes and shows just that state.
`--before REF` builds the comparison in a temporary worktree. It puts the
before and after captures together for each appearance at the captured
window size. Scroll a row horizontally when the images are wider than
the page.
The command checks column alignment and measures text contrast from the
current PNGs. `screencapture` needs Screen Recording permission for the
terminal once.

`IBIS_PSEUDO_LANGUAGE=en-XA scripts/native-macos.sh shots` takes the shots in
accented English ([decision 0080](../../docs/decisions/0080-languages.md)):
every word from the catalogue comes out accented and 30 to 40% longer, so
plain English is text that skipped the catalogue and a clipped label is one
that would clip in German. `IBIS_PSEUDO_LANGUAGE=ar-XB` takes them in
mirrored English: the whole app runs right to left and every word from the
catalogue reads backwards, so a screen that does not mirror, or a word that
reads forwards, would break in Arabic. Both work in debug builds only. They skip the
contrast check, which finds native controls by their English words. Each
shot starts its own engine, which reads the variable too; an engine that
is already running does not.

The build produces `target/native-macos/Ibis.app` with the bundle ID
`com.ibiscite.ibis.native` and a local ad-hoc signature. Opening Ibis manually
shows the picker. `--show` only affects an update relaunch, when it opens the
picker. Use ⇧⌘Y or the Ibis menu-bar item to summon it later.
To change the key, open Settings and select the shortcut next to
**Open Ibis**. **Use Default** returns to ⇧⌘Y when it is available. If
another app, including another copy of Ibis, already uses ⇧⌘Y, choose
**Shortcuts…** from the Ibis menu-bar item and record an unused shortcut.
**Open Ibis** in the same menu still opens the picker.
Quit this build before running a rebuilt bundle or supplying a new
`--file` argument to a fresh launch.

### Present Ibis

Open **Help › Ibis Demo**, then choose **Present**. The window grows to fit
its display. Use the toolbar arrows or scene menu to move through the demo.
**Presenter Notes** opens a separate window with a cue for the current scene.
Use **Replay Scene** there to run the current example again and keep the rest
of the presentation in place.
To show the floating picker during a live citation, share the display that
contains the Demo. Close **Presenter Notes** before sharing that display.
Use the text size menu to set reading text from 100% to 200%. The green
window button enters full screen.

Cite in the LaTeX, Markdown and essay samples using the real picker.
**Open in Word…** opens a disposable DOCX in installed Microsoft Word. Place
the caret in the essay and use the Ibis shortcut for an editable citation.
While the Word demo is active, the shortcut uses the Demo library in Word
and editable delivery requires the temporary DOCX. Ending the Demo closes it.
**Preview Markdown** runs Pandoc and opens the rendered notes.
**Compile PDF** runs latexmk, pdfLaTeX and BibTeX on the sample chapter.
Set `IBIS_DEMO_PANDOC` or `IBIS_DEMO_LATEXMK` to a local absolute executable
path to use a specific installation.
**Check Draft** finds the missing reference in a sample manuscript. **Reading
Pack** previews the bibliography files and reading list a collaborator would
receive. **AI App** steps through an example search, citation, and check.

Demo starts with sample references. **Import a Library Copy…** can use a
BibTeX or CSL-JSON export from a temporary Zotero library. The copy contains
bibliographic fields only. **End Demo** returns to your regular Ibis setup.

Search, citation, bibliography, lookup, document checks, and library additions
are available as Ibis actions in Shortcuts and Spotlight. Add to Library opens
the picker for review. Enable **Show references in Spotlight** in Settings › Libraries
to find the selected library’s titles in Spotlight. **Open Ibis** is also
available in the Control Center controls gallery.

Choose **Check Citations** in the picker or menu bar to check clipboard text.
The picker shows each citation with its status. Fix the mismatches Ibis can
resolve, add verified online matches, and choose **Copy Corrected Text**.

**Settings › AI Apps › Added by AI** shows additions waiting for optional
review. Keep or Remove items individually, or choose Keep All. Each addition
is citable as soon as it’s saved. The menu bar shows the review count, and an
addition receipt offers Undo.

Use **Cite with Ibis** or **Look Up DOI with Ibis** from the Services menu
with text selected. A link such as `ibis://cite?q=Invented%20Lanterns` fills
the picker’s search. Drop a PDF on the menu bar bird to preview the reference
in the picker, or drop a BibTeX file to open that library. Click a recent
citation to copy it, or Option-click to copy its bibliography entry when available.

With VoiceOver on, use the arrow keys in the search field to hear each
selected reference. VoiceOver also reads the result count after typing and
announces citation additions, removals, Undo and new picker notices.

In Settings › General, **Open at login** keeps the shortcut ready after
you log in. Ibis starts in the menu bar. If approval is needed, open
Login Items in System Settings from the same card. After three successfully
pasted or copied citations, reopen the picker to see **Open at login** when
the notice line is free. **Turn On** and **Not Now** both dismiss the offer
for good.
Sample practice and copies made when a paste fails leave the count unchanged.

With no detected library, open the picker and press Return to try sample
references. Type `lantern` and press Return to show the citation in Ibis.
**Use Your Own Library** (⇧⌘O) opens the chooser. The exercise leaves the
system clipboard and saved library untouched.

Before a library is chosen, typing in the picker opens the chooser. You can
also choose a library in Settings › Library. When Ibis detects
Zotero, choose **Use Zotero** to search your library while Zotero is open or
closed. If the previous Nightly had a Zotero library and the native app still
needs a library, choose **Use Zotero from Previous Nightly** to keep the
libraries you selected there. Ibis reads the selected library before
remembering it for future launches. The file chooser accepts BibTeX, BibLaTeX, CSL JSON,
RIS and CSV. The command-line `--file` argument sets a temporary library.

Search **Format** to find a bundled CSL style and preview it on the selected
reference. **Citation Language** chooses a bundled locale. Import a `.csl`
file from **Settings › Citing › Custom Styles**. **Projects** in the same pane
keeps a format and optional `.bib` for each project. Choose a project from
**Format** while writing in the app that should use it.

Use **Library** from the picker to search a PDF and copy a quotation with its
citation. **Quick Look PDF** (⌥⌘Y) previews the selected reference’s local PDF.
Press ⌘↩ to deliver the bibliography entry. When a typed identifier has no
local match, **Look up online** asks to enable Online actions as needed. The
result can be cited, saved to Zotero, or saved to the open `.bib`.

In the Ibis window, check a manuscript or export its references as BibTeX,
RIS, CSL-JSON, or a reading list. **Share** saves a reading pack as a ZIP or
folder in the chosen style and offers the macOS share menu for the saved pack.

What the app does, and the keys, are specified in
[Picker › Native macOS app](../../docs/design/picker.md#native-macos-app) and
[Settings › Native Settings](../../docs/design/settings.md#native-settings);
the features still to build are issues labelled `area:mac-app`, in the
tracking issue's Backlog. With the Pasting switch off or paste unavailable,
Ibis copies the citation. Automatic paste needs this copy of **Ibis**
(`com.ibiscite.ibis.native`) allowed in System Settings › Privacy & Security ›
Accessibility. The app keeps its own settings profile in Application
Support. Recent citation history holds reference identities.

The bundled engine joins a daemon from the same build. If several builds
use a profile, the newer build wins. Use an absolute `IBIS_CONFIG_DIR` for
a test run with its own daemon and settings profile. XCTest creates an
isolated profile and invented library in `.build/`. The AppKit smoke test
runs when a WindowServer session is available. Regenerate the Swift
contract with `node scripts/gen.mjs --native` after changing picker methods.

## Install Ibis

The [Nightly downloads](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true)
for Apple silicon install the native app. The disk image contains
Ibis.app (`com.ibiscite.ibis.native`), for macOS 26 and later. Nightly and
numbered builds are the same app with the same bundle ID and settings profile;
the channel only sets the version and the update feed. Quit any local native
build before opening a downloaded one.

Install Ibis in Applications from the disk image. It downloads verified
updates in the background and applies them by itself when Ibis is not in use.
Choose Restart to Update from its menu bar to apply a ready update at once. See the [release workflow](../../GUIDE.md#release)
for verification and signing.

## Build a local Nightly disk image

Run `scripts/native-macos.sh package TARGET NOTICES` on macOS. Use
`aarch64-apple-darwin` for Apple silicon or `x86_64-apple-darwin` for Intel.
Install the Rust target with `rustup target add TARGET` and give the script
the generated notices directory described in [Releasing](../../GUIDE.md#release).
The release-mode app and its bundled `ibis` are built from this checkout.
The ad-hoc signed disk image is under `target/TARGET/release/bundle/dmg/`.

### Verify disposable Sparkle packages

Use the official [Sparkle 2.10.1 distribution](https://github.com/sparkle-project/Sparkle/releases/tag/2.10.1)
and the generated notices. The opt-in build pins the distribution digest
and places the result in a separate `bundle-sparkle` directory.

```sh
(
  set -e
  target=aarch64-apple-darwin
  notices=/path/to/generated/notices
  checkout=$PWD
  bash scripts/native-macos.sh package "$target" "$notices" /path/to/Sparkle-2.10.1.tar.xz
  version=${IBIS_RELEASE_VERSION:?Set IBIS_RELEASE_VERSION to the version of the package}
  commit=$(git rev-parse HEAD | cut -c1-7)
  staging=$(mktemp -d)
  cd "$staging"
  ln -s "$checkout/target" target
  TARGET="$target" NOTICES="$notices" \
    bash "$checkout/scripts/collect-packages.sh" "target/$target/release/bundle-sparkle"
  python3 "$checkout/scripts/verify-packages.py" dist "$target" "$notices" \
    --version "$version" --build "$version+$commit" \
    --product Ibis --identifier com.ibiscite.ibis.native --native-updater
  printf 'Verified packages are in %s/dist\n' "$staging"
)
```

Run the block from the checkout root. Use `x86_64-apple-darwin` to verify the
Intel package structure. Each run creates its own `dist/` and `cli/` in a
temporary directory. When comparing builds, pass the preceding bundle's
`CFBundleVersion` as `--previous-build`.
The verifier requires an increasing numeric build, a strict signature on each
app, and identical bundle contents in the disk image and update archive.
These disposable packages carry no update feed or public update key.
