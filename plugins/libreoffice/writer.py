# SPDX-License-Identifier: MIT
"""Edit one Writer document through a private, headless UNO session."""

import json
from pathlib import Path
import secrets
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

import uno
from com.sun.star.connection import NoConnectException
from com.sun.star.document.MacroExecMode import NEVER_EXECUTE
from com.sun.star.document.UpdateDocMode import NO_UPDATE


TEXT = "com.sun.star.text."
sys.path.insert(0, str(Path(__file__).with_name("extension") / "python" / "pythonpath"))
from ibis_writer import Writer, property_value  # noqa: E402


def serve(request, desktop):
    document = desktop.loadComponentFromURL(request["url"], "_blank", 0, (
        property_value("Hidden", True), property_value("ReadOnly", request["readOnly"]),
        property_value("MacroExecutionMode", NEVER_EXECUTE), property_value("UpdateDocMode", NO_UPDATE),
    ))
    if document is None:
        raise ValueError("Writer could not open the document.")
    try:
        if not document.supportsService(TEXT + "TextDocument"):
            raise ValueError("The file is not a Writer text document.")
        if not request["readOnly"] and document.isReadonly():
            raise ValueError("Writer opened the document read-only. Close it in other apps and check permissions.")
        writer = Writer(document, request["at"])
        actions = {"read": writer.read, "placeholder": writer.placeholder, "save": writer.save}
        reply(result=None)
        for line in sys.stdin:
            args = json.loads(line)
            reply(result=actions[args.pop("action")](**args))
    finally:
        document.dispose()


def reply(**message):
    print(json.dumps(message), flush=True)


def stop(office, desktop):
    try:
        if desktop is not None and desktop.terminate():
            office.wait(timeout=20)
    except subprocess.TimeoutExpired:
        pass
    finally:
        if office.poll() is None:
            # The Windows launcher and soffice.bin both hold the private profile.
            if sys.platform == "win32":
                subprocess.run(["taskkill.exe", "/pid", str(office.pid), "/t", "/f"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            else:
                office.kill()
            office.wait()


def main():
    sys.stdin.reconfigure(encoding="utf-8")
    request = json.loads(sys.stdin.readline())
    pipe = "ibis_" + secrets.token_hex(16)
    context = uno.getComponentContext()
    resolver = context.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", context)
    with TemporaryDirectory(prefix="ibis-writer-") as profile:
        office = subprocess.Popen([
            request["soffice"], "-env:UserInstallation=" + Path(profile).as_uri(),
            "--headless", "--norestore", "--nodefault", "--nofirststartwizard",
            f"--accept=pipe,name={pipe};urp;StarOffice.ServiceManager",
        ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        desktop = None
        try:
            deadline = time.monotonic() + 60
            while True:
                try:
                    remote = resolver.resolve(f"uno:pipe,name={pipe};urp;StarOffice.ComponentContext")
                    break
                except NoConnectException:
                    if office.poll() is not None or time.monotonic() >= deadline:
                        raise ValueError("The private LibreOffice instance did not start.") from None
                    time.sleep(0.1)
            desktop = remote.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", remote)
            serve(request, desktop)
        finally:
            stop(office, desktop)


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        reply(error=str(error))
        sys.exit(1)
    except Exception as error:
        # UNO diagnostics can include document text and paths.
        reply(error=f"Writer automation failed ({type(error).__name__}).")
        sys.exit(1)
