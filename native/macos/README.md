# Ibis for macOS (native)

The native Mac app: the picker, Settings and delivery from
[decision 0065](../../docs/decisions/0065-one-warm-engine-thin-shells.md).
It targets macOS 15 and later, with Liquid Glass on macOS 26 ([decision 0066](../../docs/decisions/0066-native-shells-use-system-parts.md))
and uses the workspace Rust toolchain and Xcode 26 or its Command Line Tools.

```sh
scripts/native-macos.sh install  # rebuild, replace /Applications/Ibis.app and open it
scripts/native-macos.sh dev      # install, then open the picker on Review.csljson
scripts/native-macos.sh shots    # screenshot every review state in light and dark
scripts/native-macos.sh test
scripts/native-macos.sh run --file apps/desktop/src-tauri/resources/samples.csljson --show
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
`Settings/`, `Setup/` (the permission card) and `Shared/` (`SystemGlass`, the
text field). `shots` runs each `ReviewState` in an
isolated profile and saves the PNGs under `target/native-macos/shots`.
`screencapture` needs Screen Recording permission for the terminal once.

The build produces `target/native-macos/Ibis.app` with the bundle ID
`com.ibiscite.ibis.native` and a local ad-hoc signature. `--show` explicitly
opens the picker at launch. Use ⌥⇧⌘Y or the Ibis menu-bar item to summon it
later. To change the key, open Settings and select the shortcut next to
**Open Ibis**. Use Default returns to ⌥⇧⌘Y, which differs from the Tauri
app's shortcut so both can run side by side.
Quit this build before running a rebuilt bundle or supplying a new
`--file` argument to a fresh launch.

Choose a library in the picker or in Settings › Library. The engine checks
the file before remembering it for future launches. The chooser accepts
BibTeX, BibLaTeX, CSL JSON, RIS and CSV. The command-line `--file` argument
sets a temporary library.

What the app does, and the keys, are specified in
[Picker › Native macOS app](../../docs/design/picker.md#native-macos-app) and
[Settings › Native macOS app](../../docs/design/settings.md#native-macos-app);
the features still to build are issues labelled `area:mac-app`, in the
tracking issue's Backlog. With the Pasting switch off or paste unavailable,
Ibis copies the citation. Automatic paste needs this copy of **Ibis**
(`com.ibiscite.ibis.native`) allowed in System Settings › Privacy & Security ›
Accessibility, separately from the Tauri Ibis and Ibis Nightly. The app keeps
its own settings profile in Application Support; its recent citation history
holds reference identities.

The bundled engine joins a daemon from the same build. If several builds
use a profile, the newer build wins. Use an absolute `IBIS_CONFIG_DIR` for
a test run with its own daemon and settings profile. XCTest creates an
isolated profile and invented library in `.build/`. The AppKit smoke test
runs when a WindowServer session is available. Regenerate the Swift
contract with `node scripts/gen.mjs` after changing picker methods.
The Mac nightly still ships the Tauri app; packaging this app for it is
[#2127](https://github.com/ibiscite/ibis/issues/2127).
