# SPDX-License-Identifier: MIT
"""The Ibis menu in Writer, and the door the Ibis picker comes in by.

Each command runs `ibis libreoffice edit`, which decides what to write and
asks this side, one JSON line at a time, to read the document, place an empty
field, write fields or take a field out. Everything one command changes is
one step in Edit › Undo."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading

from com.sun.star.awt.MessageBoxButtons import BUTTONS_OK
from com.sun.star.awt.MessageBoxType import INFOBOX
from ibis_writer import Writer
# Words shown in Writer, in the person's Ibis language: Ibis writes this module
# from its catalogue when it builds the add-on. The rest come from `ibis`.
from ibis_words import WORDS

# Ibis answers within this many seconds, or the command stops.
DEADLINE = 120


# Where the Ibis picker leaves the citation it sends, as Ibis names it.
def request_path():
    user = os.environ.get("USER") or os.environ.get("USERNAME") or "user"
    folder = os.environ.get("XDG_RUNTIME_DIR") if sys.platform.startswith("linux") else None
    return os.path.join(folder or tempfile.gettempdir(), f"ibis-libreoffice-{user}.json")


# The `ibis` the picker named last, then the places Ibis installs it.
def ibis_command():
    try:
        with open(request_path(), encoding="utf-8") as file:
            named = json.load(file).get("ibis")
        if named and os.path.isfile(named):
            return named
    except (OSError, ValueError, AttributeError):
        pass
    home = os.path.expanduser("~")
    places = []
    if sys.platform == "darwin":
        places += ["/Applications/Ibis.app/Contents/MacOS/ibis",
                   os.path.join(home, "Applications", "Ibis.app", "Contents", "MacOS", "ibis")]
    if sys.platform == "win32" and os.environ.get("LOCALAPPDATA"):
        places.append(os.path.join(os.environ["LOCALAPPDATA"], "Microsoft", "WindowsApps", "ibis.exe"))
    found = shutil.which("ibis")
    places += ([found] if found else []) + [
        os.path.join(home, ".local", "bin", "ibis"), "/usr/bin/ibis", "/opt/homebrew/bin/ibis", "/usr/local/bin/ibis",
    ]
    return next((place for place in places if os.path.isfile(place)), None)


# Keeps a console window from flashing up on Windows.
def hidden():
    return {"creationflags": 0x08000000} if sys.platform == "win32" else {}


def say(text):
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821 (given by LibreOffice)
    toolkit = context.ServiceManager.createInstanceWithContext("com.sun.star.awt.Toolkit", context)
    document = XSCRIPTCONTEXT.getDocument()  # noqa: F821
    try:
        parent = document.getCurrentController().getFrame().getContainerWindow()
    except AttributeError:
        parent = toolkit.getDesktopWindow()
    toolkit.createMessageBox(parent, INFOBOX, BUTTONS_OK, "Ibis", text).execute()


def writer_document():
    """The Writer document in front. While no LibreOffice window has the
    focus, as when the picker has only just closed, the window that had it
    last, else the only Writer document open."""
    text = "com.sun.star.text.TextDocument"
    document = XSCRIPTCONTEXT.getDocument()  # noqa: F821
    if document is None:
        desktop = XSCRIPTCONTEXT.getDesktop()  # noqa: F821
        frame = desktop.getActiveFrame()
        controller = frame.getController() if frame else None
        document = controller.getModel() if controller else None
        if document is None:
            components = desktop.getComponents().createEnumeration()
            open_texts = []
            while components.hasMoreElements():
                component = components.nextElement()
                if component.supportsService(text):
                    open_texts.append(component)
            document = open_texts[0] if len(open_texts) == 1 else None
    if document is None or not document.supportsService(text):
        return None
    return document


# Runs one `ibis libreoffice edit` command against the front document.
def edit(command):
    document = writer_document()
    if document is None:
        say(WORDS["not-writer"])
        return
    ibis = ibis_command()
    if ibis is None:
        say(WORDS["no-ibis"])
        return
    writer = Writer(document, live=True)
    actions = {
        "read": writer.read,
        "placeholder": writer.placeholder,
        "remove": writer.remove,
        "write": writer.apply,
        "after": writer.after,
    }
    failed = None
    undo = document.getUndoManager()
    # Writer's Undo list names the step as the Ibis menu does.
    undo.enterUndoContext(WORDS["step-" + command])
    try:
        process = subprocess.Popen(
            [ibis, "libreoffice", "edit", command], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, encoding="utf-8", **hidden())
    except OSError:
        undo.leaveUndoContext()
        say(WORDS["no-ibis"])
        return
    watchdog = threading.Timer(DEADLINE, process.kill)
    watchdog.start()
    try:
        for line in process.stdout:
            message = json.loads(line)
            if "action" in message:
                action = actions[message.pop("action")]
                try:
                    reply = {"result": action(**message)}
                except ValueError as error:
                    reply = {"error": str(error)}
                except Exception as error:
                    # UNO errors can quote the document; only their kind goes back.
                    reply = {"error": type(error).__name__}
                process.stdin.write(json.dumps(reply) + "\n")
                process.stdin.flush()
            elif "failed" in message:
                failed = WORDS.get(message["failed"], message["failed"])
    except (OSError, ValueError, KeyError):
        failed = failed or WORDS["failed"]
    finally:
        watchdog.cancel()
        try:
            process.stdin.close()
        except OSError:
            pass
        if process.wait() != 0 and failed is None:
            failed = WORDS["failed"]
        undo.leaveUndoContext()
    if failed:
        say(failed)


# The Ibis picker sends a citation here: `ibis` holds what it chose.
def insert(*_):
    edit("insert")


def add_bibliography(*_):
    edit("bibliography")


def refresh(*_):
    edit("refresh")


# Opens the Ibis picker over Writer; its Enter comes back through `insert`.
def add_citation(*_):
    if writer_document() is None:
        say(WORDS["not-writer"])
        return
    ibis = ibis_command()
    if ibis is None:
        say(WORDS["no-ibis"])
        return
    try:
        opened = subprocess.run([ibis, "toggle"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                stderr=subprocess.DEVNULL, timeout=15, **hidden()).returncode == 0
    except subprocess.TimeoutExpired:
        opened = True
    except OSError:
        opened = False
    if not opened:
        say(WORDS["no-picker"])


g_exportedScripts = (add_citation, add_bibliography, refresh, insert)
