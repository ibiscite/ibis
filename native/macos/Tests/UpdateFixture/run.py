#!/usr/bin/env python3
"""Exercise Sparkle on a disposable installed bundle using only a loopback feed."""

import argparse
import functools
import http.server
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import threading
import time
import uuid


HERE = Path(__file__).resolve().parent
APP = "Ibis Update Fixture.app"
EXECUTABLE = "UpdateFixture"
MAX_WAIT = 45


def command(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=MAX_WAIT, **kwargs)


def build_bundle(path, version, binary, engine, sparkle, identifier, feed, public_key, *, unguarded_quit=False):
    contents = path / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    (contents / "Frameworks").mkdir()
    shutil.copy2(binary, contents / "MacOS" / EXECUTABLE)
    shutil.copy2(engine, contents / "MacOS" / "ibis")
    shutil.copy2(sparkle / "LICENSE", contents / "Resources" / "Sparkle-LICENSE")
    command("ditto", sparkle / "Sparkle.framework", contents / "Frameworks" / "Sparkle.framework")
    with (contents / "Info.plist").open("wb") as plist:
        plistlib.dump({
            "CFBundleExecutable": EXECUTABLE,
            "CFBundleIdentifier": identifier,
            "CFBundleName": "Ibis Update Fixture",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": f"1.{version}",
            "CFBundleVersion": str(version),
            "LSUIElement": True,
            "SUFeedURL": feed,
            "SUPublicEDKey": public_key,
            "SUEnableAutomaticChecks": False,
            "SUAllowsAutomaticUpdates": True,
            "SUAutomaticallyUpdate": True,
            "FixtureUnguardedQuit": unguarded_quit,
            "SUShowReleaseNotes": False,
            "SURequireSignedFeed": True,
            "SUVerifyUpdateBeforeExtraction": True,
            "SUSignedFeedFailureExpirationInterval": 0,
        }, plist)
    command("codesign", "--force", "--sign", "-", path, capture_output=True)
    command("codesign", "--verify", "--deep", "--strict", path)


def sign(sparkle, path, key):
    return command(sparkle / "bin/sign_update", "-f", "-", "-p", path,
                   input=key + "\n", text=True, capture_output=True).stdout.strip()


def publish(case, served, next_app, base_url, sparkle, key, other_key):
    archive = served / "update.zip"
    feed = served / "appcast.xml"
    command("ditto", "-c", "-k", "--keepParent", next_app, archive)
    archive_key = other_key if case == "other-archive" else key
    signature = sign(sparkle, archive, archive_key)
    feed.write_text(f"""<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Ibis Update Fixture</title>
    <item>
      <title>Fixture 1.2</title>
      <sparkle:version>2</sparkle:version>
      <sparkle:shortVersionString>1.2</sparkle:shortVersionString>
      <enclosure url="{base_url}/update.zip" length="{archive.stat().st_size}"
                 type="application/octet-stream" sparkle:edSignature="{signature}" />
    </item>
  </channel>
</rss>
""", encoding="utf-8")
    sign(sparkle, feed, other_key if case == "other-feed" else key)
    if case == "corrupt":
        with archive.open("r+b") as data:
            data.seek(100)
            byte = data.read(1)
            data.seek(100)
            data.write(bytes([byte[0] ^ 1]))


def engine_call(installed, configuration, *calls):
    # Use the bundled CLI and the same pipe protocol as the native engine fallback.
    with subprocess.Popen([installed / "Contents/MacOS/ibis", "__picker_stdio"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env={**os.environ, "IBIS_CONFIG_DIR": str(configuration)}) as process:
        def receive():
            header = process.stdout.readline()
            assert header.startswith(b"Content-Length: "), header
            assert process.stdout.readline() == b"\r\n"
            return json.loads(process.stdout.read(int(header.removeprefix(b"Content-Length: "))))

        timer = threading.Timer(MAX_WAIT, process.kill)
        timer.start()
        results = []
        try:
            for index, (method, params) in enumerate((("changes/subscribe", {}), *calls)):
                if method == "scene":
                    while True:
                        event = receive()["params"]
                        if event["kind"] == "scene" and params(event["scene"]):
                            results.append(event["scene"])
                            break
                    continue
                if callable(params):
                    params = params(results[-1])
                body = json.dumps(dict(jsonrpc="2.0", id=index, method=method, params=params)).encode()
                process.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
                process.stdin.flush()
                response = receive()
                while response.get("method") == "ibis/changed":
                    response = receive()
                assert response["id"] == index and "result" in response, response
                result = response["result"]
                if method == "library/open" and result["libraries"][0]["condition"] == "loading":
                    change = receive()
                    while change["params"]["kind"] != "opened":
                        change = receive()
                    assert change["params"]["opening"]["revision"] == result["revision"]
                    result = change["params"]["opening"]
                if index:
                    results.append(result)
            process.stdin.close()
            assert process.wait(timeout=MAX_WAIT) == 0
        finally:
            timer.cancel()
        return results


def seed_draft(installed, configuration):
    library = HERE.parent.parent / "Review.csljson"
    settings = configuration / "com.ibiscite.ibis.native" / "settings.json"
    settings.parent.mkdir(parents=True)
    settings.write_text(json.dumps(
        {"schema_version": 2, "library": {"bibtex": str(library)}, "appearance": "dark", "text_size": "larger"}))
    def press(scene, button):
        return {"opening": scene["opening"], "scene": scene["number"], "what": {"touch": "button", "id": button}}

    *_, draft = engine_call(
        installed, configuration,
        ("library/open", {"language": "en-US"}),
        ("picker/typed", lambda opened: {"opening": opened["revision"], "number": 1, "text": "shorelines, p. 7"}),
        ("scene", lambda s: s["field"]["typed"] == 1 and s.get("main")),
        ("picker/press", lambda s: press(s, "add")),
        ("scene", lambda s: s.get("main") and s["citation"]["references"][0]["added"]),
    )
    assert draft["citation"]["references"][0]["details"]["locator"] == {"term": "page", "value": "7"}, draft
    assert draft["citation"]["text"].endswith(", p. 7)"), draft
    return draft


def verify_draft(installed, configuration, before):
    opened, restored = engine_call(
        installed, configuration,
        ("library/open", {"language": "en-US", "resume": True}),
        ("scene", lambda s: s.get("main")),
    )
    assert opened["appearance"] == "dark" and opened["text_size"] == "larger", opened
    assert opened["libraries"][0]["name"] == "Review.csljson", opened
    reference, = restored["citation"]["references"]
    assert reference["added"]
    for key in ("item", "details"):
        assert reference[key] == before["citation"]["references"][0][key], restored
    assert restored["citation"]["text"] == before["citation"]["text"], restored
    print(f"resumed draft from bundled engine: {restored['citation']['text']}", flush=True)


def await_result(app, case, events, ready):
    deadline = time.monotonic() + MAX_WAIT
    while time.monotonic() < deadline:
        lines = events.read_text().splitlines()
        if any(line.startswith("error ") for line in lines) or ready(lines):
            return lines
        if app.poll() not in (None, 0):
            raise RuntimeError(f"{case} exited with status {app.returncode}")
        time.sleep(0.1)
    raise RuntimeError(f"{case} timed out: {events.read_text()}")


def installed_version(app):
    try:
        return plistlib.loads((app / "Contents/Info.plist").read_bytes())["CFBundleVersion"]
    except FileNotFoundError:
        return None


def exercise(case, root, binary, engine, sparkle, keypair, other_key, url, requests):
    public_key, key = keypair
    scenario = root / case
    install_dir = scenario / "installed"
    installed = install_dir / APP
    events = install_dir / "events"
    candidate = scenario / "build-2" / APP
    served = root / "feeds" / case
    served.mkdir()

    base_url = f"{url}/{case}"
    feed = f"{base_url}/appcast.xml"
    identifier = f"com.ibiscite.update-fixture.{uuid.uuid4().hex}"
    unguarded_quit = case == "ordinary-quit"
    build_bundle(installed, 1, binary, engine, sparkle, identifier, feed, public_key,
                 unguarded_quit=unguarded_quit)
    build_bundle(candidate, 2, binary, engine, sparkle, identifier, feed, public_key)
    publish(case, served, candidate, base_url, sparkle, key, other_key)
    events.touch()

    if case == "valid":
        configuration = scenario / "profile"
        configuration.mkdir()
        (configuration / ".ibis-test-profile").touch(exist_ok=False)
        draft = seed_draft(installed, configuration)
        files = [configuration / "com.ibiscite.ibis.native" / name
                 for name in ("settings.json", "picker-draft.json")]
        before = [file.read_bytes() for file in files]

    log = scenario / "app.log"
    with log.open("w") as app_log:
        with subprocess.Popen([installed / "Contents/MacOS" / EXECUTABLE],
                              stdout=app_log, stderr=app_log) as app:
            try:
                if case in ("valid", "ordinary-quit"):
                    waiting = ("restart action refused while draft active" if unguarded_quit
                               else "termination refused while draft active")
                    stage = await_result(app, case, events, lambda lines: waiting in lines)
                    assert waiting in stage and installed_version(installed) == "1", stage
                    assert app.poll() is None
                    (install_dir / "continue").touch()
                    await_result(app, case, events, lambda lines: installed_version(installed) == "2"
                                 if unguarded_quit else "launch 2" in lines)
                else:
                    await_result(app, case, events, lambda _: False)
                assert app.wait(timeout=5) == 0, log.read_text()
                event_log = events.read_text().splitlines()
            except BaseException:
                app.terminate()
                print(log.read_text(), flush=True)
                raise
            finally:
                print(f"{case}: {' | '.join(events.read_text().splitlines())}", flush=True)

    command("codesign", "--verify", "--deep", "--strict", installed)
    info = plistlib.loads((installed / "Contents/Info.plist").read_bytes())
    assert info["CFBundleIdentifier"] == identifier, info
    assert info["CFBundleVersion"] == ("2" if case in ("valid", "ordinary-quit") else "1"), info
    assert f"/{case}/appcast.xml" in requests, requests
    assert (f"/{case}/update.zip" in requests) == (case != "other-feed"), requests

    if case == "valid":
        assert event_log == [
            "launch 1",
            "verified and staged 2",
            "Return, marked text, and repeated Return left restart pending",
            "restart action refused while draft active",
            "termination refused while draft active",
            "explicit restart",
            "launch 2",
        ], event_log
        assert [file.read_bytes() for file in files] == before
        verify_draft(installed, configuration, draft)
    elif case == "ordinary-quit":
        # Characterize Sparkle's install-on-quit behavior without the app's guard.
        assert event_log == [
            "launch 1", "verified and staged 2",
            "restart action refused while draft active", "ordinary quit while draft active",
        ], event_log
        print("ordinary quit installed build 2 without a restart action", flush=True)
    elif case == "other-feed":
        assert event_log == ["launch 1", "error SUSparkleErrorDomain:1000 SUSparkleErrorDomain:3002"], event_log
    else:
        assert event_log[0] == "launch 1" and len(event_log) == 2, event_log
        assert event_log[-1].startswith("error SUSparkleErrorDomain:4005 "), event_log
        assert event_log[-1].endswith(" SUSparkleErrorDomain:3002"), event_log


class FeedRequest(http.server.SimpleHTTPRequestHandler):
    def log_request(self, code="-", size="-"):
        if code == 200:
            self.server.requests.append(self.path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sparkle", type=lambda path: Path(path).resolve(),
                        help="Extracted official Sparkle distribution")
    parser.add_argument("engine", type=lambda path: Path(path).resolve(),
                        help="Built Ibis CLI executable to embed in both fixtures")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="ibis-update-fixture-") as directory:
        root = Path(directory)
        binary = root / EXECUTABLE
        command("swiftc", "-warnings-as-errors", "-module-cache-path", root / "modules",
                "-F", args.sparkle, "-framework", "Sparkle",
                "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks",
                HERE / "main.swift", "-o", binary)
        key_env = {**os.environ, "DYLD_FRAMEWORK_PATH": str(args.sparkle)}

        def generate_key():
            return command(binary, "--generate-key", text=True, capture_output=True,
                           env=key_env).stdout.splitlines()

        keypair = generate_key()
        _, other_key = generate_key()
        feeds = root / "feeds"
        feeds.mkdir()
        handler = functools.partial(FeedRequest, directory=feeds)
        with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            server.requests = []
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                url = f"http://127.0.0.1:{server.server_port}"
                for case in ("other-feed", "corrupt", "other-archive", "valid", "ordinary-quit"):
                    exercise(case, root, binary, args.engine, args.sparkle, keypair, other_key, url, server.requests)
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    main()
