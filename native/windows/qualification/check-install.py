"""Exercise a stamped Windows installer and its updater in a disposable profile.

Pass the self-extractor and the ZIP of a newer build. Update bytes come from
a local fixture. By default HKCU writes go to a file. Only the manual check on
a fresh GitHub-hosted runner exercises the account's real registrations.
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


def check(setup, package, root, screenshots=None):
    feed = root / "releases"
    (feed / "stable").mkdir(parents=True)
    if screenshots:
        if (not __debug__ or os.getenv("GITHUB_ACTIONS") != "true"
                or os.getenv("RUNNER_ENVIRONMENT") != "github-hosted" or os.getenv("RUNNER_OS") != "Windows"):
            raise SystemExit("Real installation requires a disposable GitHub-hosted Windows runner")
        import installed_app as desktop
        screenshots.mkdir(parents=True, exist_ok=True)
        # These are test builds. This account is thrown away, so they may use it as their own.
        env = dict(os.environ, IBIS_TEST_PROFILE="0", IBIS_OWN_LIBRARY="1")
        for name in ("IBIS_CONFIG_DIR", "IBIS_TEST_ROOT", "IBIS_TEST_FEED"):
            env.pop(name, None)
    else:
        (root / "settings").mkdir()
        (root / "settings/.ibis-test-profile").touch(exist_ok=False)
        env = dict(os.environ, USERPROFILE=str(root), HOME=str(root), LOCALAPPDATA=str(root / "AppData/Local"),
                   APPDATA=str(root / "AppData/Roaming"), IBIS_CONFIG_DIR=str(root / "settings"),
                   IBIS_TEST_PROFILE="1", IBIS_LIBREOFFICE_PROFILE=str(root / "Writer"))
    local = Path(env["LOCALAPPDATA"])
    roaming = Path(env["APPDATA"])
    app = local / "Programs/Ibis"
    cli = app / "ibis.exe"
    link = roaming / "Microsoft/Windows/Start Menu/Programs/Ibis.lnk"

    def registration():
        if screenshots:
            return desktop.registration()
        return json.loads((local / "test-registry.json").read_text(encoding="utf-8-sig"))

    def run(*args, **options):
        return subprocess.run(args, cwd=root, env=options.pop("env", env), timeout=180, **options)

    def rpc(method, **params):
        data = json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)).encode()
        frame = f"Content-Length: {len(data)}\r\n\r\n".encode() + data
        # Only this private engine connection may consume offline update fixtures.
        offline = dict(env, IBIS_TEST_PROFILE="1", IBIS_TEST_FEED=str(feed))
        response = run(cli, "__picker_stdio", env=offline, input=frame, capture_output=True, check=True)
        reply = json.loads(response.stdout.partition(b"\r\n\r\n")[2])
        assert "result" in reply, reply
        return reply["result"]

    def request(kind, **params):
        return rpc("app/updates", kind=kind, **params)

    def offer(build):
        archive = feed / "Ibis-Windows-x64.zip"
        with archive.open("rb") as stream:
            sha = hashlib.file_digest(stream, "sha256").hexdigest()
        repo = "https://github.com/ibiscite/ibis/releases"
        release = dict(version=f"9.0.{build}", build=20991231000000 + build, size=archive.stat().st_size,
                       sha256=sha, url=f"{repo}/download/v9.0.{build}/{archive.name}", notes=f"{repo}/tag/v9.0.{build}")
        (feed / "stable/windows-x64.json").write_text(json.dumps(release))

    def picker(stop=False):
        # Only the process whose executable is under this installation.
        env["IBIS_FIXTURE_PICKER"] = str(app / "IbisPicker.exe")
        action = "ForEach-Object { $_.Kill(); $_.WaitForExit(); $_.Id }" if stop else "Select-Object -ExpandProperty Id"
        stopped = run("powershell.exe", "-NoProfile", "-Command",
            "Get-Process -Name IbisPicker -ErrorAction SilentlyContinue | "
            "Where-Object { $_.Path -eq $env:IBIS_FIXTURE_PICKER } | "
            + action,
            capture_output=True, text=True)
        return stopped.stdout.strip()

    if screenshots:
        settings = roaming / "com.ibiscite.ibis.nightly/settings.json"
        cache = local / "com.ibiscite.ibis"
        before = registration()
        assert not (app.exists() or settings.exists() or cache.exists() or link.exists() or picker())
        assert not before["Uninstall"] and not before["Run"] and app not in map(Path, before["Path"].split(";"))

    try:
        run(setup, check=True)
        entry = registration()
        assert app.is_dir() and link.is_file() and app in map(Path, entry["Path"].split(";"))
        assert entry["Uninstall"]["UninstallString"] == f'"{cli}" uninstall --yes'
        assert entry["Uninstall"]["DisplayName"] == "Ibis"
        assert Path(entry["Uninstall"]["InstallLocation"]) == app
        assert Path(entry["Uninstall"]["DisplayIcon"]) == app / "IbisPicker.exe"
        print("Installed and started", flush=True)
        original = run(cli, "--version", capture_output=True, check=True).stdout
        if screenshots:
            assert b"9.0.0" in original, original
            desktop.welcome(int(picker()), screenshots)
        previous = picker(stop=True)
        assert previous.isdigit(), previous
        if screenshots:
            library = root / "Lanterns.bib"
            shutil.copyfile(Path(__file__).resolve().parents[3] / "fixtures/matrix/bibtex.bib", library)
            assert rpc("settings/change", operation="choose-file", file=str(library))["libraries"]
            run(cli, "settings", "set", "paste", "false", check=True)
        archive = feed / "Ibis-Windows-x64.zip"
        shutil.copyfile(package, archive)
        offer(1)
        request("set-channel", channel="stable")
        request("set-checks", on=True)
        result = request("check", now=False)
        assert result["restart"] and result["state"] == "ready", result
        if screenshots:
            chosen = json.loads(settings.read_bytes())
            assert chosen["paste"] is False and chosen["update_checks"] is True
            assert Path(chosen["library"]["bibtex"]).name == library.name
        run(cli, "__apply_update", previous, check=True)
        updated = run(cli, "--version", capture_output=True, check=True).stdout
        assert updated != original, "Pass two builds with different versions"
        print(original.decode().strip(), "->", updated.decode().strip(), flush=True)
        print("Scheduled check, verified download and relaunch passed", flush=True)
        if screenshots:
            assert b"9.0.1" in updated, updated
            document = root / "Study.md"
            desktop.cite(int(picker()), screenshots, document)
            saved = {path: path.read_bytes() for path in (library, document)}
        previous = picker(stop=True)
        assert previous.isdigit(), previous
        with zipfile.ZipFile(archive, "w") as broken:
            for name in ("IbisPicker.exe", "ibis.exe", "IbisPicker.dll", "ibis_native_ffi.dll",
                         "IbisPicker.pri", "IbisOCR.exe", "pdfium.dll"):
                broken.writestr(name, b"invalid executable")
        offer(2)
        assert request("check", now=True)["state"] == "available"
        assert request("install")["restart"]
        # CreateProcess can report a bad format (193) or a machine type
        # mismatch (216) for the invalid image. A download failure won't do.
        # The restored app can inherit stderr, so don't wait for a pipe to close.
        with (root / "rollback.log").open("w+b") as log:
            failed = run(cli, "__apply_update", previous, stderr=log)
            log.seek(0)
            error = log.read()
            assert failed.returncode != 0 and any(code in error for code in (b"code: 193,", b"code: 216,")), error
        assert run(cli, "--version", capture_output=True, check=True).stdout == updated
        print("Failed launch rolled back", flush=True)
        assert picker().isdigit()
        if screenshots:
            desktop.recovered(int(picker()), screenshots)
            picker(stop=True)
            link.unlink()
            run(cli, "repair", "--yes", check=True)
            assert link.is_file() and registration() == (entry | {"Run": f'"{app / "IbisPicker.exe"}" --startup'})
            assert not cache.exists(), cache
            repaired = json.loads(settings.read_bytes())
            desktop.sign_in(app, root, env, screenshots)
            signed_in = json.loads(settings.read_bytes())
            # Run exactly what Windows reads from Installed apps.
            command = registration()["Uninstall"]["UninstallString"]
            assert command == f'"{cli}" uninstall --yes'
            subprocess.run(command, cwd=root, env=env, timeout=180, check=True)
        else:
            run(cli, "uninstall", "--yes", check=True)
        entry = registration()
        assert not link.exists(), link
        assert not app.exists(), app
        if screenshots:
            assert not entry["Uninstall"] and not entry["Run"] and not cache.exists()
            assert list(filter(None, entry["Path"].split(";"))) == list(filter(None, before["Path"].split(";")))
            for path, data in saved.items():
                assert path.read_bytes() == data, path.name
            # Opening the picker can record notices in the settings file.
            # Check the user's choices across the entire journey.
            removed = json.loads(settings.read_bytes())
            previous_settings = chosen
            for stage, values in (("repair", repaired), ("login", signed_in), ("removal", removed)):
                changed = [k for k in previous_settings.keys() | values.keys() if previous_settings.get(k) != values.get(k)]
                print(f"Settings fields changed at {stage}: {sorted(changed)}")
                assert all(values[k] == chosen[k] for k in chosen if k not in ("picker_notices", "delights")), stage
                previous_settings = values
            print("Removed from Installed apps. Library, document and settings intact.", flush=True)
        else:
            assert not entry["Uninstall"] and not entry["Path"], entry
        # The cleanup worker sleeps a second before each of 120 attempts.
        # Allow time for PowerShell to start and the deletions themselves.
        deadline = time.monotonic() + 150
        while any(app.parent.glob(".ibis-*")) and time.monotonic() < deadline:
            time.sleep(1)
        assert not any(app.parent.glob(".ibis-*")) and not picker()
        print("Removed installation and registration", flush=True)
    finally:
        picker(stop=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setup", type=Path)
    parser.add_argument("package", type=Path)
    parser.add_argument("--screenshots", type=Path, help="use the fresh GitHub runner's account and save WinUI screenshots")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="Ibis test ", ignore_cleanup_errors=True) as profile:
        check(args.setup.resolve(), args.package.resolve(), Path(profile), args.screenshots)
