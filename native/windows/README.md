# Windows picker development build

The WinUI 3 picker opens the repository’s invented library. Type `vale` and
use Down and Up to move between the two matches. The preview follows the
highlight. Press Return or choose **Copy citation** to copy the highlighted
citation as plain text. A successful copy clears the search field. Rust
checks the displayed citation before WinUI writes it to the clipboard.
Use the format button in the citation bar to choose a format for this
citation. The highlight stays on the same result. Use **Use default format**
to restore the engine's usual format.

The picker opens at a height that fits two results and the citation bar.
Resize it with the standard window controls to see more rows. Search uses
the Ibis mark and supports Windows text size and contrast settings.

Open **Settings** beside Search or press Ctrl+, when the picker is active.
Settings groups General, Appearance and Library. Under Appearance,
**Search field symbol** changes the leading icon and saves the choice.
General reads the version from the bundled engine. Library shows the
bundled source and lets you reload it or reconnect if the engine is
unavailable. Press Escape in Settings to return to the control that opened it.

## Build and open

Use a Windows x64 development machine with the .NET 8 SDK, Rust, and the
Visual Studio C++ build tools. From the repository root in PowerShell:

```powershell
cargo build -p ibis --locked
$bundle = Join-Path $PWD 'target/winui-picker'
dotnet build native/windows/IbisPicker -p:Platform=x64 --output $bundle
Copy-Item target/debug/ibis.exe $bundle
Start-Process (Join-Path $bundle 'IbisPicker.exe')
```

This is an unpackaged build with the Windows App SDK runtime beside it. The
bundled CLI runs the picker session on its private standard streams so search,
preview, checked copy and acknowledgement share one turn sequence. The
sample-library build also serves as the first step toward personal library
setup, a global shortcut, paste delivery, and an installed MSIX package.

## Compare the two transports

The console probe compares search, keyboard movement and preview text through
the daemon and the private standard-stream engine. It also checks that the
private engine refuses a superseded preview and can copy again after a refused
write. A Unix host exercises the daemon turns through its local socket.

```powershell
$env:IBIS_CONFIG_DIR = Join-Path ([IO.Path]::GetTempPath()) ("ibis-picker-" + [guid]::NewGuid())
dotnet run --project native/windows/Probe -- target/debug/ibis.exe fixtures/website/sample.bib
Remove-Item Env:IBIS_CONFIG_DIR
```

The probe checks the client and engine. Window activation, focus, keyboard
input and assistive technology need a Windows desktop.
