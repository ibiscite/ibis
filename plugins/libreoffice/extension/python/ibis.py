# SPDX-License-Identifier: MIT
"""The Ibis menu in Writer, and the door the Ibis picker comes in by.

Each command runs `ibis libreoffice edit`, which decides what to write and
asks this side, one JSON line at a time, to read the document, place an empty
field, write fields or take a field out. Everything one command changes is
one step in Edit › Undo."""

import json
import os
import subprocess
import sys
import threading

from com.sun.star.awt.MessageBoxButtons import BUTTONS_OK
from com.sun.star.awt.MessageBoxType import INFOBOX
from ibis_writer import Writer
# Ibis writes this module when it builds the add-on: the words shown in Writer,
# in the person's Ibis language (the rest come from `ibis`), and the `ibis`
# that built it, the one program this add-on runs.
from ibis_build import IBIS, WORDS

# Ibis answers within this many seconds, or the command stops.
DEADLINE = 120


# The Ibis that built this add-on, or a fixed install location if it moved.
def ibis_command():
    home = os.path.expanduser("~")
    places = [IBIS] if IBIS else []
    if sys.platform == "darwin":
        places += ["/Applications/Ibis.app/Contents/MacOS/ibis",
                   os.path.join(home, "Applications", "Ibis.app", "Contents", "MacOS", "ibis")]
    elif sys.platform == "win32":
        if os.environ.get("LOCALAPPDATA"):
            places.append(os.path.join(os.environ["LOCALAPPDATA"], "Microsoft", "WindowsApps", "ibis.exe"))
    elif sys.platform.startswith("linux"):
        places += ["/usr/bin/ibis", "/usr/local/bin/ibis"]
    return next((place for place in places if os.path.isabs(place) and os.path.isfile(place)), None)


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
    ibis = ibis_command()
    if command == "insert" and (document is None or ibis is None):
        # The picker waits for this to claim its citation; unclaimed, it pastes it.
        return
    if document is None:
        say(WORDS["not-writer"])
        return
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
    undo = None
    try:
        process = subprocess.Popen(
            [ibis, "libreoffice", "edit", command], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, encoding="utf-8", **hidden())
    except OSError:
        if command != "insert":
            say(WORDS["no-ibis"])
        return
    watchdog = threading.Timer(DEADLINE, process.kill)
    watchdog.start()
    try:
        for line in process.stdout:
            message = json.loads(line)
            if "action" in message:
                if undo is None:
                    # A late insert gets no actions and leaves Undo alone.
                    manager = document.getUndoManager()
                    manager.enterUndoContext(WORDS["step-" + command])
                    undo = manager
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
                failed = message["failed"]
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
        if undo is not None:
            undo.leaveUndoContext()
    # Nothing waited from the picker: it took its citation back and pasted it.
    if failed == "no-citation":
        return
    if failed:
        message = WORDS.get(failed, failed)
        if command == "insert":
            message += "\n\n" + WORDS["on-clipboard"]
        say(message)


# The Ibis picker sends a citation here, and `ibis` holds what it chose.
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
