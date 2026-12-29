# Windows picker development build

In a fresh development profile, choose the bundled `sample.bib` in Welcome.
Type `vale` in the WinUI 3 picker and
use Down and Up to move between the two matches. The preview follows the
highlight. The engine supplies notices in English. When a citation is ready,
the button names the app that was in front when the picker opened, such as
**Paste into Notepad**. Press Return or choose it to paste the highlighted
citation there. The picker hides and the app receives one Ctrl+V.
With the default shortcuts, Ctrl+C copies the citation when you have no text selected.
Alt+Return opens the page or locator. When pasting is off or the target only
allows copying, Return copies. A clipboard change before delivery stops the write.
If the selected citation form is unsupported, the notice explains
the problem and delivery is disabled. If a library fails to open, the status
line names it. Rust checks the displayed citation and writes the clipboard.
The paste checks live in `crates/ibis-native-ffi/src/windows.rs`.
Use the format button in the citation bar to choose a format for this
citation. The highlight stays on the same result. Use **Use default format**
to restore the engine's usual format.

The picker opens as a borderless Acrylic popup near the upper third of
the active display. Use Ctrl+Shift+Y to reopen it when the shortcut is
available, or choose **Open Ibis** from the Ibis notification-area icon.
The same menu opens the library chooser and Settings. Choose **Quit Ibis**
to remove the icon and release the shortcut. To connect a bibliography from
Explorer, choose **Keep Window Open** in **Commands** before dragging the file
onto the picker. The connected library is available in search and reopens on
the next launch. Clicking outside dismisses the picker when **Keep Window Open**
is off. Escape clears a typed search first and dismisses the picker when the
search is empty. Alt+F4 quits the picker. Search uses the Ibis mark
and follows Windows text size and contrast settings. The byline includes the date when available.

Open **Settings** from the notification-area menu or press Ctrl+, when the picker is active.
The window has [the same pages as on every system](../../docs/design/settings.md#native-settings). Under Libraries, use
**Choose Library…** to open a bibliography. If a replacement is refused or
you cancel, Ibis keeps the current source and returns keyboard focus to the
library button. The chosen source reopens on the next launch. If it moves,
use **Find…** to choose a replacement. Settings keeps the last known source
readable when the engine disconnects and offers **Reconnect engine**.
Shortcuts shows the opening shortcut when registered. About shows the
bundled engine version, the creator and the open source licences. **Copy
Version** includes the build commit when available. Press Escape to close Settings and return focus.

## Build and open

Use Windows x64 with the .NET 10 SDK, Rust and Visual Studio C++ build tools.
Run the repository's shell scripts with Git Bash, not the WSL `bash`.
Choose **Quit Ibis** from the tray before rebuilding or opening this copy.
A second launch in the same Windows account summons the running picker.

From the repository root in PowerShell:

```powershell
cargo fetch --locked
if ($LASTEXITCODE) { throw 'Cargo fetch failed.' }
cargo build -p ibis -p ibis-native-ffi -p ibis-gen --locked
if ($LASTEXITCODE) { throw 'Cargo build failed.' }
node scripts/gen.mjs --native target/debug/ibis-gen.exe
if ($LASTEXITCODE) { throw 'Writing the engine contract failed.' }

$bundle = Join-Path $PWD 'target/winui-picker'
dotnet build native/windows/IbisPicker -p:Platform=x64 --output $bundle
if ($LASTEXITCODE) { throw 'WinUI build failed.' }
Copy-Item target/debug/ibis.exe, target/debug/ibis_native_ffi.dll, target/debug/IbisOCR.exe $bundle -ErrorAction Stop

$previousProfile = $env:IBIS_CONFIG_DIR
try {
    $env:IBIS_CONFIG_DIR = Join-Path $bundle 'test-profile'
    if (-not (Test-Path -LiteralPath $env:IBIS_CONFIG_DIR)) {
        $profileDir = New-Item -ItemType Directory -Path $env:IBIS_CONFIG_DIR -ErrorAction Stop
        New-Item -ItemType File -Path (Join-Path $profileDir.FullName '.ibis-test-profile') -ErrorAction Stop
    }
    Start-Process (Join-Path $bundle 'IbisPicker.exe')
} finally {
    $env:IBIS_CONFIG_DIR = $previousProfile
}
```

The launch keeps its development profile under the bundle directory, so
settings carry over between builds. Choose the `sample.bib` in that directory
when Welcome opens. The staged `IbisOCR.exe` handles PDF pages and OCR.

This is an unpackaged build with the Windows App SDK runtime beside it. The
bundled CLI relays the picker session to the warm engine, or runs one of its
own when none can be reached, so search, preview, checked delivery and
acknowledgement share one turn sequence. The relay holds the engine's delivery
fence until the paste has finished. Each showing captures the app then in
front and can resume a recently dismissed draft.

## Check the engine contract

The picker sends and decodes every engine call through `EngineContract.g.cs`,
which each build makes from the engine's method schemas. For an editor, run
`node scripts/gen.mjs --native`. The
contract tests read the picker scenes and tasks in the fixture, check one
answer per task, then open an invented library with the private engine.
Use `--picker-messages` alone to run the picker fixture checks without an engine.

```powershell
cargo build --locked -p ibis
dotnet run --project native/windows/ContractTests -- target/debug/ibis.exe
```
