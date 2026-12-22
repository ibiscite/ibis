"""Exercise a stamped Windows installer and its updater in a disposable profile.

Pass the self-extractor and the ZIP of a newer build. All network bytes come
from a local fixture. The Start shortcut is real; HKCU writes are recorded
under LOCALAPPDATA instead of changing the account running this check.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import zipfile


def check(setup, package, root):
    local = root / "AppData/Local"
    roaming = root / "AppData/Roaming"
    app = local / "Programs/Ibis"
    cli = app / "ibis.exe"
    feed = root / "releases"
    link = roaming / "Microsoft/Windows/Start Menu/Programs/Ibis.lnk"
    registry = local / "test-registry.json"
    (feed / "stable").mkdir(parents=True)
    env = dict(os.environ, USERPROFILE=str(root), HOME=str(root), LOCALAPPDATA=str(local),
               APPDATA=str(roaming), IBIS_CONFIG_DIR=str(root / "settings"), IBIS_TEST_PROFILE="1",
               IBIS_TEST_FEED=str(feed), IBIS_LIBREOFFICE_PROFILE=str(root / "Writer"))

    def run(*args, **options):
        return subprocess.run(args, cwd=root, env=env, timeout=180, **options)

    def request(kind, **params):
        data = json.dumps(dict(jsonrpc="2.0", id=1, method="app/updates", params=dict(kind=kind, **params))).encode()
        frame = f"Content-Length: {len(data)}\r\n\r\n".encode() + data
        response = run(cli, "__picker_stdio", input=frame, capture_output=True, check=True)
        reply = json.loads(response.stdout.partition(b"\r\n\r\n")[2])
        assert "result" in reply, reply
        return reply["result"]

    def offer(build):
        archive = feed / "Ibis-Windows-x64.zip"
        with archive.open("rb") as stream:
            sha = hashlib.file_digest(stream, "sha256").hexdigest()
        repo = "https://github.com/ibiscite/ibis/releases"
        release = dict(version=f"9.0.{build}", build=20991231000000 + build, size=archive.stat().st_size,
                       sha256=sha, url=f"{repo}/download/v9.0.{build}/{archive.name}", notes=f"{repo}/tag/v9.0.{build}")
        (feed / "stable/windows-x64.json").write_text(json.dumps(release))

    def picker(stop=False):
        # Only the process whose executable is under this temporary profile.
        env["IBIS_FIXTURE_PICKER"] = str(app / "IbisPicker.exe")
        action = "ForEach-Object { $_.Kill(); $_.WaitForExit(); $_.Id }" if stop else "Select-Object -ExpandProperty Id"
        stopped = run("powershell.exe", "-NoProfile", "-Command",
            "Get-Process -Name IbisPicker -ErrorAction SilentlyContinue | "
            "Where-Object { $_.Path -eq $env:IBIS_FIXTURE_PICKER } | "
            + action,
            capture_output=True, text=True)
        return stopped.stdout.strip()

    try:
        run(setup, check=True)
        entry = json.loads(registry.read_text(encoding="utf-8-sig"))
        assert app.is_dir() and link.is_file() and app in map(Path, entry["Path"].split(";"))
        assert entry["Uninstall"]["UninstallString"] == f'"{cli}" uninstall --yes'
        print("Installed and started", flush=True)
        original = run(cli, "--version", capture_output=True, check=True).stdout
        previous = picker(stop=True)
        assert previous.isdigit(), previous
        archive = feed / "Ibis-Windows-x64.zip"
        shutil.copyfile(package, archive)
        request("set-channel", channel="stable")
        offer(1)
        request("set-checks", on=True)
        result = request("check", now=False)
        assert result["restart"] and result["state"] == "ready", result
        run(cli, "__apply_update", previous, check=True)
        updated = run(cli, "--version", capture_output=True, check=True).stdout
        assert updated != original, "Pass two builds with different versions"
        print(original.decode().strip(), "->", updated.decode().strip(), flush=True)
        print("Scheduled check, verified download and relaunch passed", flush=True)
        previous = picker(stop=True)
        assert previous.isdigit(), previous
        with zipfile.ZipFile(archive, "w") as broken:
            for name in ("IbisPicker.exe", "ibis.exe", "IbisPicker.dll", "ibis_native_ffi.dll",
                         "IbisPicker.pri", "IbisOCR.exe", "pdfium.dll"):
                broken.writestr(name, b"invalid executable")
        offer(2)
        assert request("check", now=True)["state"] == "available"
        assert request("install")["restart"]
        assert run(cli, "__apply_update", previous, stderr=subprocess.DEVNULL).returncode != 0
        assert run(cli, "--version", capture_output=True, check=True).stdout == updated
        print("Failed launch rolled back", flush=True)
        assert picker().isdigit()
        run(cli, "uninstall", "--yes", check=True)
        entry = json.loads(registry.read_text(encoding="utf-8-sig"))
        assert not link.exists(), link
        assert not app.exists(), app
        assert not entry["Uninstall"] and not entry["Path"], entry
        for _ in range(120):
            if not any(app.parent.glob(".ibis-*")):
                break
            time.sleep(1)
        assert not any(app.parent.glob(".ibis-*")) and not picker()
        print("Removed installation and registration", flush=True)
    finally:
        picker(stop=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setup", type=Path)
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="Ibis test ", ignore_cleanup_errors=True) as profile:
        check(args.setup.resolve(), args.package.resolve(), Path(profile))
