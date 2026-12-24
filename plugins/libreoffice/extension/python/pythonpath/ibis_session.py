# SPDX-License-Identifier: MIT
"""One `ibis libreoffice edit` command on one open Writer document.

`ibis` decides what to write and asks this side, one bounded frame at a time,
to read the document, place an empty field, write fields or take one out.
Everything one command changes is one step in Edit › Undo."""

import json
import os
import secrets
import subprocess
import sys
import threading

from com.sun.star.awt.MessageBoxButtons import BUTTONS_OK, BUTTONS_YES_NO, DEFAULT_BUTTON_NO
from com.sun.star.awt.MessageBoxType import INFOBOX, QUERYBOX
from ibis_writer import Writer, WriterError
# Ibis writes this module when it builds the add-on: the words shown in Writer,
# in the person's Ibis language (the rest come from `ibis`), and the `ibis`
# that built it, the one program this add-on runs.
from ibis_build import IBIS, WORDS, MAX_FRAME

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


def message_box(context, document, text, question=False):
    toolkit = context.ServiceManager.createInstanceWithContext("com.sun.star.awt.Toolkit", context)
    try:
        parent = document.getCurrentController().getFrame().getContainerWindow()
    except AttributeError:
        parent = toolkit.getDesktopWindow()
    kind, buttons = (QUERYBOX, BUTTONS_YES_NO | DEFAULT_BUTTON_NO) if question else (INFOBOX, BUTTONS_OK)
    return toolkit.createMessageBox(parent, kind, buttons, WORDS["title"], text).execute()


def frames(stream):
    while header := stream.readline(80):
        if not header.startswith(b"Content-Length: ") or stream.read(2) != b"\r\n":
            raise ValueError
        size = int(header.split(b":")[1])
        if not 0 < size <= MAX_FRAME:
            raise ValueError
        yield json.loads(stream.read(size))


def run(writer, command, *args, title="", **asked):
    """What Ibis made of the command: its outcome, or the key of what stopped it.
    `asked` answers the questions a command from the menu may have."""
    document = writer.document
    actions = {
        "read": writer.read,
        "selected": writer.selected,
        "places": writer.places,
        "convert": writer.convert,
        "placeholder": writer.placeholder,
        "remove": writer.remove,
        "write": writer.apply,
        "after": writer.after,
        **asked,
    }
    ibis = ibis_command()
    if ibis is None:
        return None, "no-ibis"
    done, failed = None, None
    undo = None
    try:
        process = subprocess.Popen(
            [ibis, "libreoffice", "edit", command, *args], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, **hidden())
    except OSError:
        return None, "no-ibis"
    watchdog = threading.Timer(DEADLINE, process.kill)
    watchdog.start()
    try:
        for message in frames(process.stdout):
            if "action" in message:
                if undo is None and message["action"] in ("placeholder", "convert", "write"):
                    # A late insert gets no actions and leaves Undo alone.
                    manager = document.getUndoManager()
                    manager.enterUndoContext(title)
                    undo = manager
                action = actions[message.pop("action")]
                try:
                    reply = {"result": action(**message)}
                except WriterError as error:
                    reply = {"error": str(error)}
                except Exception as error:
                    # UNO errors can quote the document; only their kind goes back.
                    reply = {"error": type(error).__name__}
                body = json.dumps(reply, ensure_ascii=False).encode()
                if len(body) > MAX_FRAME:
                    raise ValueError
                process.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
                process.stdin.flush()
            elif "failed" in message:
                failed = message["failed"]
            elif "done" in message:
                done = message["done"]
                break
        else:
            failed = failed or "unfinished"
    except Exception:
        failed = "unfinished"
        process.kill()
    finally:
        try:
            process.stdin.close()
        except OSError:
            pass
        if process.wait() != 0 and failed is None:
            failed = "unfinished"
        watchdog.cancel()
        if undo is not None:
            undo.leaveUndoContext()
    return done, failed


class Lent:
    """The citations as Word fields while a Word file is written, then as they were.
    `failed` says what stopped it, when the file gets them as plain text."""

    def __init__(self, document):
        self.document = document
        self.modified = document.isModified()
        controller = document.getCurrentController()
        self.selection = controller.getSelection() if controller else None
        self.writer = Writer(document)
        self.writer.lending = "ibis-" + secrets.token_hex(8)
        document.lockControllers()
        if document.getUndoManager().isLocked():  # Undo is what puts the document back.
            self.failed = "unfinished"
            return
        try:
            self.failed = run(self.writer, "to-word", title=self.writer.lending)[1]
            if self.failed:
                self.writer.give_back()  # Plain text in the file, and no half of it.
        except BaseException:
            document.unlockControllers()
            raise

    def give_back(self, modified=None):
        try:
            self.writer.give_back()
            if self.selection is not None:
                self.document.getCurrentController().select(self.selection)
        finally:
            self.document.unlockControllers()
            self.document.setModified(self.modified if modified is None else modified)
