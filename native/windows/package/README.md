# Windows x64 development zip

Build the native picker and its self-contained runtimes on Windows x64 with the .NET 8 SDK, Visual Studio C++ build tools, Rust and Python 3.11 or later. Use the three notice files from the same checkout’s Preview notices job or generate them with `scripts/third-party-notices.py`. The script publishes WinUI into a fresh directory, adds the adjacent engine and its paste library, collects NuGet notices and prints the zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
cargo build --locked -p ibis -p ibis-native-ffi --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64-dev.zip
$destination = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
Expand-Archive target/Ibis-Windows-x64-dev.zip $destination
python native/windows/package/package.py check $destination
python -B native/windows/qualification/check-picker.py (Join-Path $destination IbisPicker.exe)
```

Open `IbisPicker.exe` from the extracted folder. It opens the invented sample library and pastes or copies citations using the adjacent `ibis.exe` and `ibis_native_ffi.dll`. Keep the whole folder together. Record the tested commit, printed archive digest and qualification output with the result.

To build the unsigned Store package from that zip on a machine with the Windows SDK:

```powershell
./scripts/build-msix.ps1 -Package target/Ibis-Windows-x64-dev.zip -Version 0.3.13 -Product Ibis
```

The package is written to `store/Ibis-Windows.msix`. Windows users can install
[Ibis 0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13) until native Nightlies ship.
