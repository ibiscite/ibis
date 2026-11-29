# Windows picker development build

The WinUI 3 picker opens the repository’s invented library. Type `vale` and
use Down and Up to move between the two matches. The preview follows the
highlight. Rust owns search, selection and citation formatting.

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
bundled CLI starts the same-user daemon on demand and relays picker turns
through the authenticated named pipe. A development build has a window and a
sample library. Installed qualification, a global shortcut, citation delivery,
personal library setup, and an MSIX package are future work.

## Compare the two transports

This console probe uses the same client as the window. It opens the sample,
compares keyboard movement and citation text with the private engine over
standard streams, and checks that a rejected search leaves the connection
usable. A Unix host exercises the same daemon turns through its local socket.

```powershell
$env:IBIS_CONFIG_DIR = Join-Path ([IO.Path]::GetTempPath()) ("ibis-picker-" + [guid]::NewGuid())
dotnet run --project native/windows/Probe -- target/debug/ibis.exe fixtures/website/sample.bib
Remove-Item Env:IBIS_CONFIG_DIR
```

The probe checks the client and engine. Window activation, focus, keyboard
input and assistive technology need a Windows desktop.
