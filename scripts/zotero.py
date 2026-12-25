#!/usr/bin/env python3
"""A real Zotero with an empty, throwaway library, for checks: its own folder and port, no window, nothing of the person's.

  python3 scripts/zotero.py COMMAND...   run COMMAND with IBIS_REAL_ZOTERO set to the port and
                                         IBIS_REAL_ZOTERO_HOME to its home folder, then close Zotero

Uses the program named in ZOTERO, or on Linux downloads the version below once. When Zotero has a newer one, put it here,
run `scripts/dev.sh check real --record` and read in the difference what changed for Ibis."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request

VERSION = "10.0.11"
SHA256 = "5e86706d8e6f326d2d88e3f657f4a60012359b2d16f2aae1cd3e686320b2dc77"
# The bucket behind zotero.org's download page.
SOURCE = f"https://zotero-download.s3.amazonaws.com/client/release/{VERSION}/Zotero-{VERSION}_linux-x86_64.tar.xz"
KEY = "a" * 32  # What Zotero keeps after "Always Allow". The tests send the same.


def program():
    if named := os.environ.get("ZOTERO"):
        return named
    if sys.platform != "linux":
        raise SystemExit("Name the Zotero program in ZOTERO.")
    folder = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "ibis-zotero" / VERSION
    if not folder.exists():
        folder.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=folder.parent) as place:
            archive = Path(place) / "zotero.tar.xz"
            with urllib.request.urlopen(SOURCE, timeout=60) as answer, archive.open("wb") as file:
                shutil.copyfileobj(answer, file)
            with archive.open("rb") as file:
                if hashlib.file_digest(file, "sha256").hexdigest() != SHA256:
                    raise SystemExit("The downloaded Zotero is not the expected one.")
            with tarfile.open(archive) as files:
                files.extractall(place, filter="data")
            (Path(place) / "Zotero_linux-x86_64").rename(folder)
    return str(folder / "zotero")


def prepare(home, port, **more):
    """A new profile in `home`, a folder of its own, where Zotero keeps profiles on Linux."""
    profiles, data = home / ".zotero/zotero", home / "data"
    profile = profiles / "profile"
    profile.mkdir(parents=True)
    data.mkdir()
    (profiles / "profiles.ini").write_text("[Profile0]\nName=invented\nIsRelative=1\nPath=profile\nDefault=1\n")
    settings = {"dataDir": str(data), "useDataDir": True, "firstRun2": False, "firstRunGuidance": False,
                "httpServer.port": port, "httpServer.localAPI.enabled": True, "automaticScraperUpdates": False,
                "sync.autoSync": False, "reportTranslationFailure": False,
                "api.url": "http://127.0.0.1:9/"}  # Nothing is sent to zotero.org.
    lines = {f"extensions.zotero.{name}": value for name, value in settings.items()} | {"app.update.enabled": False} | more
    (profile / "prefs.js").write_text("".join(f"user_pref({json.dumps(name)}, {json.dumps(value)});\n" for name, value in lines.items()))
    (profile / "localAPIKeys.json").write_text(json.dumps({"keys": [{"key": KEY, "appName": "Ibis", "remember": True}]}))
    return profile


def answers(port):
    try:
        return urllib.request.urlopen(f"http://127.0.0.1:{port}/api/users/0/items?limit=1", timeout=5).read()
    except OSError:
        return None


@contextmanager
def opened(home, port):
    """Zotero on the profile `prepare` made, until it is closed again."""
    environment = {name: value for name, value in os.environ.items() if not name.startswith("IBIS_")} | {"HOME": str(home)}
    with open(home / "zotero.log", "a") as log:
        process = subprocess.Popen([program(), "-headless", "-no-remote", "-profile", str(home / ".zotero/zotero/profile")], env=environment,
                                   stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    try:
        until = time.monotonic() + 60
        while not answers(port):
            if process.poll() is not None or time.monotonic() > until:
                raise SystemExit("Zotero did not start:\n" + (home / "zotero.log").read_text()[-2000:])
            time.sleep(.1)
        yield
    finally:
        stop(process)


def stop(process):
    if os.name == "nt":
        process.terminate()
        process.wait(30)
        return
    # On Linux the program is a script, and the real one is its child: wait for both, or the database stays locked.
    for sign in [signal.SIGTERM] + [0] * 200 + [signal.SIGKILL]:
        process.poll()
        try:
            os.killpg(process.pid, sign)
        except ProcessLookupError:
            return
        time.sleep(.1)


def join_group(home):
    """A group with nothing in it. Zotero gets groups only from zotero.org."""
    with sqlite3.connect(home / "data/zotero.sqlite") as database:
        library = database.execute("INSERT INTO libraries (type, editable, filesEditable) VALUES ('group', 1, 1)").lastrowid
        database.execute("INSERT INTO groups (groupID, libraryID, name, description, version) VALUES (7, ?, 'Invented readers', '', 1)", (library,))
    database.close()


def main(command):
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="ibis-zotero-", ignore_cleanup_errors=True) as home:
        home = Path(home).resolve()
        prepare(home, port)
        with opened(home, port):
            pass
        join_group(home)
        with opened(home, port):
            return subprocess.run(command, env=os.environ | {"IBIS_REAL_ZOTERO": str(port), "IBIS_REAL_ZOTERO_HOME": str(home)}).returncode


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    sys.exit(main(sys.argv[1:]))
