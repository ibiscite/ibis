# Windows x64 zip

The Nightly ships the native picker as `Ibis-Windows-x64.zip`: the WinUI
picker, its self-contained runtimes and the matching `ibis.exe`, unpackaged.
Build it on Windows x64 with the .NET 8 SDK, Visual Studio C++ build tools,
Rust and Python 3.11 or later. Use the three notice files from the same
checkout’s Preview notices job or generate them with
`scripts/third-party-notices.py`. The script publishes WinUI into a fresh
directory, adds the adjacent engine, collects NuGet notices and prints the
zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
$env:IBIS_VERSION = "$(node scripts/release-version.mjs version)+$(git rev-parse --short=7 HEAD)"
cargo build --locked -p ibis --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64.zip
python native/windows/package/package.py verify target/Ibis-Windows-x64.zip $env:IBIS_VERSION
$destination = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
Expand-Archive target/Ibis-Windows-x64.zip $destination
python -B native/windows/qualification/check-picker.py (Join-Path $destination IbisPicker.exe)
```

`verify` unpacks the zip, checks every packaged file and runs the packaged
`ibis.exe`, which must report the given version and cite from the invented
sample library. `check-picker.py` then drives the unpacked picker on an
unlocked desktop. Record the tested commit, printed archive digest and
qualification output with the result.

To use it, unpack the zip and open `IbisPicker.exe`. Keep the whole folder
together: the picker uses the `ibis.exe` beside it, which is also the command
line. With no library chosen, it opens the invented sample library. There are
no automatic updates yet: to update, quit Ibis and replace the folder with a
newer download. Microsoft explains this layout in its
[self-contained deployment guide](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/self-contained-deploy/deploy-self-contained-apps).

To build the unsigned Store package from that zip on a machine with the Windows SDK:

```powershell
./scripts/build-msix.ps1 -Package target/Ibis-Windows-x64.zip -Version 0.3.13 -Product Ibis
```

The package is written to `store/Ibis-Windows.msix`.
