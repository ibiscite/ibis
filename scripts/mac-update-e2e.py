"""Loopback appcast and installed-process checks for the native Mac update."""
import functools
import http.server
import plistlib
import ssl
import subprocess
import sys
import time
from pathlib import Path


def serve(work):
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=work / "feed")
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(work / "tls.pem", work / "tls.key")
        server.socket = context.wrap_socket(server.socket, server_side=True)
        (work / "port").write_text(str(server.server_port))
        server.serve_forever()


def verify(app, original_pid):
    plist = app / "Contents/Info.plist"
    executable = str(app.resolve() / "Contents/MacOS/IbisNative")
    identifier = "com.ibiscite.ibis.native"
    build = None
    grant = None
    deadline = time.monotonic() + 240
    while time.monotonic() < deadline:
        result = subprocess.run(["defaults", "export", identifier, "-"], capture_output=True, check=False)
        settings = plistlib.loads(result.stdout) if result.returncode == 0 else {}
        failure = settings.get("lastUpdateFailure")
        if failure is not None:
            raise SystemExit(f"Sparkle recorded a failure: {failure}")
        grant = settings.get("lastUpdateGrant")
        if plist.exists():
            build = plistlib.loads(plist.read_bytes())
        if grant and build and build["CFBundleVersion"] == "1002":
            assert build["CFBundleShortVersionString"] == "0.0.0-nightly.1002", build
            assert grant["fromBuild"] == "1001" and grant["toBuild"] == "1002", grant
            assert grant["before"] is False and grant["after"] is False, grant
            processes = subprocess.check_output(["ps", "-axww", "-o", "pid=,comm="], text=True)
            pids = [pid for pid, command in (line.split(None, 1) for line in processes.splitlines())
                    if command == executable or command == str(app / "Contents/MacOS/IbisNative")]
            if len(pids) == 1 and original_pid not in pids:
                print("Build 1002 replaced build 1001 and relaunched. No update failure. Accessibility not granted.")
                return
        time.sleep(1)
    raise SystemExit(f"Update timed out. Installed build: {build and build['CFBundleVersion']}. Grant check: {grant}")


if __name__ == "__main__":
    if sys.argv[1] == "serve":
        serve(Path(sys.argv[2]))
    else:
        verify(Path(sys.argv[2]), sys.argv[3])
