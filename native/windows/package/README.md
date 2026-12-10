# Windows x64 packages

This development package can be built and qualified locally.

## Build and check a Nightly zip

Build on Windows x64 with the .NET 8 SDK, Visual Studio C++ build tools, Rust,
Node.js and Python 3.11 or later. Use the three notice files from the same
checkout’s Release notices job or generate them with
`scripts/third-party-notices.py`. The packager publishes WinUI into a fresh
directory, adds the adjacent engine and paste DLL, collects NuGet notices and
prints the zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
$env:IBIS_VERSION = "0.3.14-nightly.20261207000000+$(git rev-parse --short=7 HEAD)"
cargo build --locked -p ibis -p ibis-native-ffi --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64.zip
$destination = Join-Path target ([guid]::NewGuid().ToString())
python native/windows/package/package.py verify target/Ibis-Windows-x64.zip $destination $env:IBIS_VERSION
python -B native/windows/qualification/check-picker.py (Join-Path $destination IbisPicker.exe)
```

The Windows release job runs the same verifier. It checks the bundled CLI's
version and citation, then uses WinUI's engine client to save the sample library
in a temporary profile, reopen it in a fresh engine process, and verify
`(Vale, 2024)` through the picker client's checked copy path. The verifier uses
the .NET SDK and leaves the desktop and clipboard alone.

Run the picker check separately in an interactive desktop session. Record the
tested commit, archive digest and qualification output with the result.

## Build a Store package

To build the unsigned MSIX from the zip on a machine with the Windows SDK,
run the packager with the version you intend to submit.

```powershell
./scripts/build-msix.ps1 -Package target/Ibis-Windows-x64.zip -Version 0.3.13 -Product Ibis
```

The package is written to `store/Ibis-Windows.msix`.

## Check an MSIX upgrade candidate

Compare the previous and candidate packages before the Windows 11 install
test. This reads the manifests from the finished packages and requires the
same identity and an increasing package version. Use `-Output` to build into
scratch paths. For successive Nightlies with the same base release version:

```powershell
./scripts/build-msix.ps1 -Package target/previous.zip -Version 0.4.1-nightly.20261231235959 -Product 'Ibis Nightly' -Output target/previous.msix
./scripts/build-msix.ps1 -Package target/candidate.zip -Version 0.4.1-nightly.20270101000000 -Product 'Ibis Nightly' -Output target/candidate.msix
python native/windows/package/package.py verify-msix-upgrade target/previous.msix target/candidate.msix
```

The Nightly MSIX has its own identity. Its manifest version orders releases by
UTC timestamp. The app still reports the version of its bundled engine.
Finish qualification on a disposable Windows 11 account with two signed
candidates. Choose the sample library in the first install, upgrade in place,
then launch the candidate from Start and confirm it kept the library and can
deliver the same citation.
