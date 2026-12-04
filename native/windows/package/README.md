# Windows x64 development zip

Build the native picker and its self-contained runtimes on Windows x64 with the .NET 8 SDK, Visual Studio C++ build tools, Rust and Python 3.11 or later. Use the three notice files from the same checkout’s Preview notices job or generate them with `scripts/third-party-notices.py`. The script publishes WinUI into a fresh directory, adds the adjacent engine, collects NuGet notices and prints the zip’s SHA-256.

From the repository root in PowerShell, with the generated files under `target/notices`:

```powershell
cargo build --locked -p ibis --release --target x86_64-pc-windows-msvc
python native/windows/package/package.py build target/x86_64-pc-windows-msvc/release/ibis.exe target/notices target/Ibis-Windows-x64-dev.zip
$destination = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
Expand-Archive target/Ibis-Windows-x64-dev.zip $destination
python native/windows/package/package.py check $destination
python -B native/windows/qualification/check-picker.py (Join-Path $destination IbisPicker.exe)
```

Open `IbisPicker.exe` from the extracted folder. It opens the invented sample library and copies citations using the adjacent `ibis.exe`. Keep the whole folder together. Record the tested commit, printed archive digest and qualification output with the result.

This developer zip uses unpackaged deployment. For the Windows installer, use the [newest numbered release](https://github.com/ibiscite/ibis/releases/latest). [Microsoft’s self-contained deployment guide](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/self-contained-deploy/deploy-self-contained-apps)
