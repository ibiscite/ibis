# Windows lane

Start here to make the Windows app fully native with the same features as the
Mac app. The Mac app is the reference: match what it does, using WinUI 3 parts
the way the [Windows design guide](design/windows-and-linux.md) describes.

## Read first

1. [AGENTS.md](../AGENTS.md) and [GUIDE.md](../GUIDE.md): rules, branches, tests, release.
2. [native/windows/README.md](../native/windows/README.md): what the Windows picker does today, how to build and run it.
3. [Native parity ledger](native-parity.md): every outcome with its Mac file and the Windows state.
4. [Design](design.md) and the [Windows and Linux design guide](design/windows-and-linux.md); [layout](design/layout.md) holds the shared numbers.
5. Decisions [0065](decisions/0065-one-warm-engine-thin-shells.md) (one warm engine, thin shells), [0066](decisions/0066-native-shells-use-system-parts.md) (system parts) and [0076](decisions/0076-lanes-and-thin-clients.md) (lanes).

## How Ibis is split

| Layer | Where | Owns |
| --- | --- | --- |
| Engine | `crates/` (Rust) | Libraries, search, the picker session (query, results, highlight, draft, format, preview), citations, settings and their words, the command table, delivery checks, Word fields |
| Contract | `node scripts/gen.mjs` | Generates `EngineContract.g.cs`, `SettingsContract.g.cs` and `LayoutTokens.g.cs` from the engine's schemas. Never edit `.g.cs` by hand |
| Windows shell | `native/windows/IbisPicker` (C#, WinUI 3) | Windows, hot key, tray, file pickers, login item, drawing |
| Windows system calls | `crates/ibis-native-ffi/src/windows.rs` | Clipboard and the checked paste |
| Word on Windows | `crates/ibis-cli/src/word.rs`, `plugins/word` | Live Zotero-format fields through COM |

The shell sends intents and draws the state the engine returns. When Mac
behavior lives in Swift but is not about macOS, move it into the engine first in
its own small PR, then call it from both shells.

## The Mac reference

- Code: `native/macos/Sources/IbisNative/`, grouped by job. `Picker/` maps to the
  `PickerWindow.*.cs` files, `Settings/` to `SettingsWindow` and `SettingsRows`,
  `Setup/` to `WelcomeWindow`, `App/StatusItemMenu.swift` to `NotificationArea.cs`,
  `App/WordPane.swift` to `WordPane.cs`. `Home/` (the Ibis window: Check
  Library, Tidy File, share packs, cited since opening) has no Windows
  counterpart yet beyond `IbisWindow.cs`.
- Build to compare against: the current Nightly on the
  [releases page](https://github.com/ibiscite/ibis/releases) (Apple silicon).
- Screens: on a Mac, `bash scripts/native-macos.sh shots` writes a light and
  dark gallery of every review state with codes such as P1. Ask the maintainer
  for it when you need a state you cannot read from the code.

## Build and test on Windows

Windows 10 22H2 or Windows 11 x64, .NET 8 SDK, Visual Studio C++ build tools,
Rust from `rust-toolchain.toml`, Node 26 and Python 3.11 or later. Run the
repository's shell scripts with Git Bash, not the WSL `bash`. Run
`bash scripts/sweep.sh --install` once per checkout.

| Step | Command |
| --- | --- |
| Build and run the picker | The PowerShell block in [native/windows/README.md](../native/windows/README.md#build-and-open) |
| Engine tests | `cargo nextest run -p CRATE FILTER` |
| Contract round trip | `cargo test --locked -p ibis --test daemon shell_replies`, then `dotnet run --project native/windows/ContractTests` |
| Engine transports | `dotnet run --project native/windows/Probe -- target/debug/ibis.exe fixtures/website/sample.bib` |
| Real desktop check | `python -B native/windows/qualification/check-picker.py "$bundle/IbisPicker.exe"` ([details](../native/windows/qualification/README.md)) |
| Package | `native/windows/package/package.py build` and `verify` ([details](../native/windows/package/README.md)) |

On a PR, **Build Windows** builds the WinUI project and checks the engine for
`x86_64-pc-windows-msvc`. It does not drive the UI, so run the desktop check
yourself and paste its output in the PR.

## What is left

As of 2026-12-10 the ledger has 24 Windows outcomes kept, 68 open and 4
dropped, against 77 kept on the Mac. The open work, in a sensible order:

1. **A screenshot command.** The Mac has `native-macos.sh shots` and Linux has
   `native/linux/shots.py`; Windows has none. Build it on UI Automation
   (`qualification/win32.py` has the input helpers) with the same state codes,
   so every PR can show Mac and Windows side by side.
2. **Picker parity.** Several references in one citation, locators, forms,
   affixes, undo, redo and resume; recent citations when search is empty;
   peek, open and reveal; format previews; drag a library onto the picker.
3. **Settings parity.** Every page, settings search, appearance, the shortcut
   recorder with conflict recovery, recent-citation controls, projects.
4. **Zotero.** Find the installation, group libraries, profiles and the saved copy.
5. **Install and update.** The direct installer or MSIX, background updates
   and the Stable/Nightly switch ([TODO](../TODO.md#windows)).
6. **The Ibis window and Word.** Home's jobs and the Word pane's preferences,
   matching the Mac.
7. **Accessibility and input.** Narrator, high contrast, text size and Japanese IME.

The ledger predates some Mac surfaces: the Ibis window jobs, Word pane
preferences, the Obsidian pane, citation verification and Spotlight. Add a row
to `docs/parity-native.json` when you start one, and run
`node scripts/gen.mjs --docs`.

An earlier unpushed Windows branch, `local/win-r2b` at `0116a914`, is kept as
a git bundle by the maintainer. Compare it with `main` before reusing any of
it; expect a conflict in `SettingsWindow.xaml.cs`.

## Ground rules

- One small PR per change, titled in Conventional Commits style, squash
  auto-merge once **Checks** passes.
- Each Windows PR shows the affected screens on Mac and Windows side by side,
  in light and dark, and names the root cause of any fix.
- Update the ledger when an outcome changes.
- Use invented data and a test profile (`IBIS_CONFIG_DIR`). Never touch a real
  Zotero library, and never change another app's settings.
- No Windows Nightly until Windows matches the Mac feature for feature and
  passes the [first-citation check](compatibility.md#first-citation-check).
  Releases are run by hand.
