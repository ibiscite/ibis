# SPDX-License-Identifier: MIT
# Edit one Writer document through a private, headless UNO session.

from contextlib import contextmanager, suppress
import json
from pathlib import Path
import secrets
import subprocess
import sys
from tempfile import TemporaryDirectory, TemporaryFile
import time

import uno
from com.sun.star.connection import NoConnectException
from com.sun.star.document.MacroExecMode import NEVER_EXECUTE
from com.sun.star.document.UpdateDocMode import NO_UPDATE


TEXT = "com.sun.star.text."
sys.path.insert(0, str(Path(__file__).with_name("extension") / "python" / "pythonpath"))
import ibis_writer  # noqa: E402
from ibis_writer import Writer, WriterError, property_value, read_prefs  # noqa: E402

# LibreOffice frees a field's parameters without its lock when another process
# lets go of them, and can crash at the next change. So this process never does.
held = []


def parameters(field):
    held.append(field.Parameters)
    return held[-1]


ibis_writer.parameters = parameters


def serve(request, desktop, context):
    document = desktop.loadComponentFromURL(request["url"], "_blank", 0, (
        property_value("Hidden", True), property_value("ReadOnly", request["readOnly"]),
        property_value("MacroExecutionMode", NEVER_EXECUTE), property_value("UpdateDocMode", NO_UPDATE),
    ))
    if document is None:
        raise WriterError("open")
    try:
        if not document.supportsService(TEXT + "TextDocument"):
            raise WriterError("format")
        if not request["readOnly"] and document.isReadonly():
            raise WriterError("read-only")
        writer = Writer(document, request["at"], context=context)
        actions = {"read": writer.read, "places": writer.places, "convert": writer.convert, "preceding": writer.preceding, "placeholder": writer.placeholder, "save": writer.save}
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


@contextmanager
def office(soffice, profile):
    """A headless LibreOffice with its own profile: its desktop and context."""
    pipe = "ibis_" + secrets.token_hex(16)
    context = uno.getComponentContext()
    resolver = context.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", context)
    said = TemporaryFile()
    process = subprocess.Popen([
        soffice, "-env:UserInstallation=" + profile,
        "--headless", "--norestore", "--nodefault", "--nofirststartwizard",
        f"--accept=pipe,name={pipe};urp;StarOffice.ServiceManager",
    ], stdout=subprocess.DEVNULL, stderr=said)
    desktop = None
    try:
        deadline = time.monotonic() + 60
        while True:
            try:
                remote = resolver.resolve(f"uno:pipe,name={pipe};urp;StarOffice.ComponentContext")
                break
            except NoConnectException:
                if process.poll() is not None or time.monotonic() >= deadline:
                    raise WriterError("start") from None
                time.sleep(0.1)
        desktop = remote.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", remote)
        yield desktop, remote
    except Exception:
        # When LibreOffice itself ended, what it said is all there is to go on.
        with suppress(subprocess.TimeoutExpired):
            code = process.wait(timeout=5)
            desktop = None
            said.seek(0)
            print(f"LibreOffice ended with {code}:", said.read()[-8000:].decode(errors="replace"), file=sys.stderr)
        raise
    finally:
        stop(process, desktop)
        said.close()


def main():
    sys.stdin.reconfigure(encoding="utf-8")
    request = json.loads(sys.stdin.readline())
    with TemporaryDirectory(prefix="ibis-writer-") as profile, office(
            request["soffice"], Path(profile).as_uri()) as (desktop, context):
        serve(request, desktop, context)


if __name__ == "__main__":
    try:
        main()
    except WriterError as error:
        reply(error=str(error))
        sys.exit(1)
    except Exception as error:
        # UNO diagnostics can include document text and paths.
        reply(error="automation", kind=type(error).__name__)
        sys.exit(1)
