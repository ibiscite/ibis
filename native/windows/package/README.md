# Windows x64 packages

Open **Ibis-Windows-x64.exe** once. The self-extractor installs the same files
as the update ZIP in `%LOCALAPPDATA%\Programs\Ibis`. It creates a Start shortcut,
adds the command to the user PATH for new terminals, registers Installed apps
and starts Ibis. Writer registration uses LibreOffice's per-user extension
manager when available. Word needs certificate consent and Obsidian needs a
vault choice in Welcome. No administrator rights are required.

The ZIP is the update payload. Copies extracted elsewhere and MSIX do not
own this folder. Check for updates and automatic updates use the selected
channel. On a failed launch Ibis restores the previous directory. Remove Ibis
in Settings or run `ibis uninstall` to remove the per-user installation.
Libraries, documents and Ibis settings stay.

To exercise the local feed without touching the account's registry, pass
two stamped builds to `python native/windows/qualification/check-install.py
OLD/Ibis-Windows-x64.exe NEW/Ibis-Windows-x64.zip`. On a disposable Windows
account also check Start, a new terminal, launch at login, repair and
removal from Installed apps. Check MSIX separately.

## Build and check a Nightly installer

Build packages on Windows x64 with the .NET 10 SDK, Windows SDK 10.0.26100.0,
Visual Studio C++ build tools, Rust, Node.js and Python 3.11 or later.
The picker targets .NET 8 and the Command Palette provider targets .NET 10.
Use the three notice files from the same checkout’s Release notices job or generate them with
`scripts/third-party-notices.py`. The packager publishes WinUI into a fresh
directory, adds the adjacent engine and paste DLL, collects NuGet notices and
prints the zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
$env:IBIS_BUILD_COMMIT = git rev-parse HEAD
$env:IBIS_BUNDLE_VERSION = "20261207000000"
$env:IBIS_VERSION = "0.3.14-nightly.20261207000000+$($env:IBIS_BUILD_COMMIT.Substring(0, 7))"
cargo build --locked -p ibis -p ibis-native-ffi --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64.zip
python scripts/installer.py target/x86_64-pc-windows-msvc/release/ibis-install.exe target/Ibis-Windows-x64.zip target/Ibis-Windows-x64.exe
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

## Qualify the x64 build on hosted Windows 11 Arm

In **Actions → Windows 11 Arm qualification**, run the workflow on the branch
to qualify. It builds the WinUI ZIP and unsigned MSIX on an x64 runner and
passes both to a standard `windows-11-arm` runner as short-lived artifacts.
The Arm job records the OS build, host architecture and session, then verifies
the ZIP, tests unpacked startup and the picker input journey, and attempts
MSIX sideload, CLI alias and Start activation with a runner-only test certificate.
Use the individual results and logs to see where a hosted session stopped.
The result is for an x64 build under emulation. Native Windows 11 x64 desktop
acceptance and an installed upgrade still require their own evidence.

The [first hosted run](https://github.com/ibiscite/ibis/actions/runs/48488154140)
passed ZIP verification, unpacked startup, MSIX registration, the CLI alias
and Start activation on Windows 11 Enterprise build 26200, Arm64. The picker
input check saw the window but could not bring it forward, so it sent no keys.

## Build a Store package

To build the unsigned MSIX from the zip on a machine with the Windows SDK,
run the packager with the version you intend to submit.

```powershell
./scripts/build-msix.ps1 -Package target/Ibis-Windows-x64.zip -Version 0.3.13 -Product Ibis
```

The package is written to `store/Ibis-Windows.msix`.

## PowerToys Command Palette

The full MSIX registers IbisPalette with the Windows package catalog. The ZIP
includes the same server and a separate **unsigned** identity package.
Sign that identity with the trusted Ibis publisher before distribution.
Extracting the ZIP alone does not register anything. To opt in with a signed
ZIP identity, keep the extracted folder in place and run Windows PowerShell.

```powershell
$folder = (Resolve-Path .\Ibis).ProviderPath
Add-AppxPackage -Path (Join-Path $folder IbisPalette.msix) -ExternalLocation $folder
```

Use one installation at a time. Enable the Ibis extension in PowerToys.
In Ibis Settings > Libraries > PowerToys Command Palette, choose a library.
Open Ibis inside Command Palette and type at least two characters. No library
is shared by default. Clear a checkmark to revoke access. Before moving or
removing a ZIP install, remove just its registration with
`Get-AppxPackage -Name Ibiscite.Ibis.Palette | Remove-AppxPackage`.
For a full MSIX, uninstall the app normally.

### Qualify both installations

On a disposable Windows account with no Ibis installation, run the catalog
check separately for each trusted, signed candidate. The check installs the
package, verifies discovery, removes it and checks the catalog again.
It also works without PowerToys installed. Run the picker check in an
unlocked session with the staged binaries. It uses a temporary profile.

```powershell
$check = ".\native\windows\qualification\check-command-palette.ps1"
& $check -Package "$folder\IbisPalette.msix" -ZipDirectory $folder
& $check -Package ".\store\Ibis-Windows.msix"
python -B native/windows/qualification/check-picker.py "$folder\IbisPicker.exe" --command-palette
```

For each channel, reinstall with PowerToys running. Choose only the invented
sample library. Check no hits before granting access, search for Vale and
open a result with Ibis closed, then another with it running. Revoke access
with a result still visible. Selecting it must leave the picker unchanged.
Remove the package and reload Command Palette. Confirm Ibis is gone and
the sample file remains.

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
