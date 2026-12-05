# Windows x64 packages

Download `Ibis-Windows-x64.zip` from [Ibis Nightly](https://github.com/ibiscite/ibis/releases/tag/nightly)
for Windows 10 22H2 or Windows 11 on x64. Unpack it, keep the folder together
and open `IbisPicker.exe`. The folder contains `ibis.exe` for the command
line. To update, quit Ibis and replace the folder with the newest download.

## Build and check a Nightly zip

Build on Windows x64 with the .NET 8 SDK, Visual Studio C++ build tools, Rust,
Node.js and Python 3.11 or later. Use the three notice files from the same
checkout’s Preview notices job or generate them with
`scripts/third-party-notices.py`. The packager publishes WinUI into a fresh
directory, adds the adjacent engine and paste DLL, collects NuGet notices and
prints the zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
$env:IBIS_VERSION = "$(node scripts/release-version.mjs version)+$(git rev-parse --short=7 HEAD)"
cargo build --locked -p ibis -p ibis-native-ffi --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64.zip
$destination = Join-Path target ([guid]::NewGuid().ToString())
python native/windows/package/package.py verify target/Ibis-Windows-x64.zip $destination $env:IBIS_VERSION
python -B native/windows/qualification/check-picker.py (Join-Path $destination IbisPicker.exe)
```

The verifier checks the packaged version and renders a citation from the
invented sample library with the bundled CLI. Run the picker check in an
interactive desktop session. Record the tested commit, archive digest and
qualification output with the result.

## Build a Store package

To build the unsigned MSIX from the zip on a machine with the Windows SDK,
run the packager with the version you intend to submit.

```powershell
./scripts/build-msix.ps1 -Package target/Ibis-Windows-x64.zip -Version 0.3.13 -Product Ibis
```

The package is written to `store/Ibis-Windows.msix`.
