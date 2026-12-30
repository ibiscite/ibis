# SPDX-License-Identifier: MIT
"""One `ibis libreoffice edit` command on one open Writer document.

`ibis` decides what to write and asks this side, one bounded frame at a time,
to read the document, place an empty field, write fields or take one out.
Everything one command changes is one step in Edit › Undo."""

from contextlib import nullcontext, suppress
from hashlib import sha256
from itertools import chain
import json
import os
import secrets
import subprocess
import sys
import threading
import time

import unohelper
from com.sun.star.awt import XTopWindowListener
from com.sun.star.awt.MessageBoxButtons import BUTTONS_OK, BUTTONS_YES_NO, DEFAULT_BUTTON_NO
from com.sun.star.awt.MessageBoxType import INFOBOX, QUERYBOX
from com.sun.star.document import XDocumentEventListener, XUndoAction, XUndoManagerListener
from ibis_writer import BIBLIOGRAPHY, CITATION, NUMBERED, Place, Writer, WriterError, remember, seen
# Ibis writes this module when it builds the add-on: the words shown in Writer,
# in the person's Ibis language (the rest come from `ibis`), and the `ibis`
# that built it, the one program this add-on runs.
from ibis_build import IBIS, WORDS, MAX_FRAME

# Ibis says something within this many seconds, or the command stops. While it
# writes many citations it says how far it is.
DEADLINE = 120
# How long a save waits for Ibis to begin, and to finish. A list can wait for the
# next save. A missed conversion leaves plain text in a Word file, so that one
# gives a cold start and a long paper their time. A missing Ibis fails at once.
SAVE_WAIT = {"save": (0.15, 1.25), "to-word": (5, 30)}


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
    for place in places:
        if os.path.isabs(place) and os.path.isfile(place):
            return place
    borrow(None)
    return None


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


told = set()  # What each document's person was told, which once is enough for.


# Only fingerprints, never a reference to the document or a copy of its text.
listed = {}
known_marks = {}  # Unlike the current list, this document's history survives Undo and Redo.


def inventory(document):
    lists = [name for name in document.getTextSections().getElementNames() if name.startswith(BIBLIOGRAPHY)]
    if len(lists) != 1 or '"ibisText":' not in lists[0]:
        return None
    contents = document.getReferenceMarks()
    marks = [name for name in contents.getElementNames() if name.startswith("ZOTERO_ITEM ")]
    if any(not name.startswith(CITATION) or '"ibisStyle":' not in name for name in marks):
        return None
    held = ((name, contents.getByName(name)) for name in dict.fromkeys(marks))
    places = tuple((sha256(code.encode()).digest(), story, note)
                   for _, story, note, _, _, _, code in Writer(document).locations(held))
    return sha256(lists[0].encode()).digest(), places


class UndoList(unohelper.Base, XUndoAction):
    """The next save must compare with the list Undo or Redo brought back."""

    Title = ""

    def __init__(self, uid, before, after):
        self.uid, self.before, self.after = uid, before, after

    def undo(self):
        listed[self.uid] = self.before

    def redo(self):
        listed[self.uid] = self.after


def remember_list(document, step=None):
    """Take a baseline on opening and after a successful Ibis edit, never on typing."""
    with suppress(Exception):
        uid = document.RuntimeUID
        before = listed.pop(uid, None)
        current = inventory(document)
        if step and current != before:
            step.manager.addUndoAction(UndoList(uid, before, current))
        if current:
            known_marks.setdefault(uid, set()).update(mark for mark, _, _ in current[1])
            if not step:
                # The last save may have missed an update. Trust the codes on open,
                # but verify the list on the first save. A removed number may now
                # appear only in the list and a plain-text copy.
                texts = remember(document)
                sections = document.getTextSections()
                name = next(name for name in sections.getElementNames() if name.startswith(BIBLIOGRAPHY))
                for line in sections.getByName(name).getAnchor().String.splitlines():
                    label = line.partition("\t")[0]
                    if NUMBERED.fullmatch(label):
                        texts.add(label)
                current = (current[0], None)
            listed[uid] = current
            return True
    return False


def save_plan(writer, command):
    """The same bounded exchange as a menu command, including the read after writing."""
    title = WORDS["step-refresh"] if command == "save" else writer.lending
    done, failed = run(writer, command, title=title)
    if done and not failed or command == "save" and failed == "delayed":
        return True


def list_action(writer, before, current):
    """Refresh, do nothing, or explain why the list must wait."""
    if not current or current[0] != before[0]:
        return "save-stale"
    known = known_marks[writer.document.RuntimeUID]
    if any(mark not in known for mark, _, _ in current[1]):
        return "save-stale"
    survey = writer.look_over()
    if survey.concealed:
        return "save-hidden"
    if survey.copied:
        return "copied"
    if survey.word or writer.document.RecordChanges:
        return "save-stale" if current != before else None
    return "refresh" if current != before else None


def update_list(document):
    uid = document.RuntimeUID
    before = listed.get(uid)
    if not before or document.isReadonly():
        return None
    writer = Writer(document, live=True)
    with writer.still():
        current = inventory(document)
        action = list_action(writer, before, current)
        if action != "refresh":
            return action
        if not save_plan(writer, "save"):
            return "save-stale"
        # An already correct list needs no write or Undo to confirm it.
        if listed.get(uid) == before:
            listed[uid] = current
    return None


def once(document, key):
    """Whether this is the first time to say it about the document."""
    first = (document.RuntimeUID, key) not in told
    told.add((document.RuntimeUID, key))
    return first


def now():
    return int(time.time() * 1000)


class Window(unohelper.Base, XTopWindowListener):
    """Where the cursor stood in a document's window each time it lost the keyboard,
    as to the picker, or got it back. Newest last."""

    def __init__(self, document):
        self.document = document
        self.uid = document.RuntimeUID
        self.places, self.started = [], now()
        self.window = document.getCurrentController().getFrame().getContainerWindow()
        self.listen()

    def listen(self):
        self.window.addTopWindowListener(self)

    def note(self, kept):
        place = NOWHERE  # As with a picture selected.
        with suppress(Exception):
            place = Place(self.document)
        self.places = [*self.places[-5:], (now(), kept, place)]

    def windowDeactivated(self, _):
        self.note(True)

    def windowActivated(self, _):
        self.note(False)

    def windowOpened(self, _):
        pass

    windowClosing = windowClosed = windowMinimized = windowNormalized = windowOpened

    def disposing(self, _):
        self.document = self.window = None
        self.places = []

    def at(self, pressed):
        """The place at Return. None when the window had the keyboard then: the cursor is still there."""
        if self.started > pressed:
            return NOWHERE
        before = [(kept, place) for moment, kept, place in self.places if moment <= pressed]
        if before and before[-1][0]:
            return before[-1][1]
        # By what is known, the window had the keyboard at Return, or nothing is known. News of
        # typing comes after news of the keyboard, so without any the cursor is where it was.
        after = [(kept, place) for moment, kept, place in self.places if moment > pressed]
        if not after:
            return None
        # News that it lost the keyboard came too late to say what was typed before it.
        kept, place = after[0]
        return NOWHERE if kept else place


class Front(unohelper.Base, XDocumentEventListener):
    """When another document last came to the front. The same one after the
    picker, a menu or a dialog is no change."""

    def __init__(self, context, document):
        self.opening = None
        self.closed = False
        self.document, self.changed, self.started = document and document.RuntimeUID, None, now()
        self.shown = [(self.started, self.document)]  # Which one was in front from when on. Newest last.
        self.windows = []
        context.getValueByName("/singletons/com.sun.star.frame.theGlobalEventBroadcaster").addDocumentEventListener(self)

    def documentEventOccured(self, event):
        document = getattr(event.Source, "RuntimeUID", None)
        if event.EventName == "OnFocus" and document and document != self.document:
            # A visit elsewhere before Return is harmless if the original
            # model and saved location are back in front when Writer inserts.
            self.show(document)
            self.changed = now()
        if event.EventName in ("OnSaveAsDone", "OnUnload") and self.opening and self.opening[1] == document:
            self.opening = None
        if event.EventName == "OnUnload":
            self.windows = [window for window in self.windows if window.uid != document]
            seen.pop(document, None)
            listed.pop(document, None)
            known_marks.pop(document, None)
            told.difference_update({entry for entry in told if entry[0] == document})

    def disposing(self, _):
        self.closed = True
        borrow(None)

    def watch(self, document):
        """Hears when a window of `document` loses the keyboard."""
        with suppress(Exception):  # Without a window there is no cursor either.
            shown = document.getCurrentController().getFrame().getContainerWindow()
            if not any(window.window == shown for window in self.windows):
                self.windows.append(Window(document))

    def place(self, document, pressed):
        """Where the cursor of `document` stood at `pressed`, the time of Return."""
        with suppress(Exception):
            shown = document.getCurrentController().getFrame().getContainerWindow()
            for window in self.windows:
                if window.window == shown:
                    return window.at(pressed)
        return NOWHERE

    def at(self, moment):
        """The document in front at `moment`. None if nobody saw."""
        return next((document for since, document in reversed(self.shown) if since < moment), None)

    def show(self, document):
        if document != self.document:
            self.document = document
            self.shown = [*self.shown[-99:], (now(), document)]

    def moved_since(self, moment):
        """A time still to come is from before the clock was set back."""
        return self.changed is not None and moment <= self.changed <= now()


class Nowhere:
    """Ibis can't tell where the cursor stood, and never guesses."""

    def find(self):
        return None


NOWHERE = Nowhere()
front = None  # Kept from the first call to the add-on on, for as long as LibreOffice runs.


def watch_front(context, document):
    global front
    front = front or Front(context, document)
    if document is not None:
        front.watch(document)
    return front


def frames(stream):
    while header := stream.readline(80):
        if not header.endswith(b"\n"):
            raise EOFError
        separator = stream.read(2)
        if len(separator) != 2:
            raise EOFError
        if not header.startswith(b"Content-Length: ") or separator != b"\r\n":
            raise ValueError
        size = int(header.split(b":")[1])
        if not 0 < size <= MAX_FRAME:
            raise ValueError
        body = stream.read(size)
        if len(body) != size:
            raise EOFError
        yield json.loads(body)


def send(process, message):
    body = json.dumps(message, ensure_ascii=False).encode()
    if len(body) > MAX_FRAME:
        raise ValueError
    process.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    process.stdin.flush()


# At most one idle helper. A second window never borrows a pipe in use.
idle = []
idle_lock = threading.Lock()


def finish(process):
    with suppress(OSError):
        process.stdin.close()
    process.stdout.close()
    try:
        process.wait(timeout=1)
    except subprocess.TimeoutExpired:
        with suppress(OSError):
            process.kill()
        with suppress(subprocess.TimeoutExpired):
            process.wait(timeout=1)


def executable(path):
    info = os.stat(path)
    return path, info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def borrow(ibis):
    """Take the idle helper for this executable, or close it if it no longer matches."""
    with idle_lock:
        if not idle:
            return None
        saved, process, timer = idle.pop()
        timer.cancel()
    if saved == ibis and process.poll() is None:
        return process
    finish(process)
    return None


def park(ibis, process):
    def expire():
        with idle_lock:
            if not idle or idle[0][2] is not timer:
                return
            idle.pop()
        finish(process)

    with idle_lock:
        if idle or front and front.closed:
            return False
        timer = threading.Timer(DEADLINE, expire)
        timer.daemon = True
        idle.append((ibis, process, timer))
        timer.start()
        return True


class Step(unohelper.Base, XUndoManagerListener):
    """One step in Edit › Undo. What stops partway goes back as a whole."""

    def __init__(self, document, title):
        self.manager = document.getUndoManager()
        self.changed = self.alone = False
        self.manager.addUndoManagerListener(self)
        self.manager.enterUndoContext(title)

    def end(self, failed):
        """What to say in the end, given what stopped the command, if anything."""
        try:
            self.manager.leaveUndoContext()
        except Exception:
            failed = failed or "unfinished"
        try:
            self.manager.removeUndoManagerListener(self)
        except Exception:
            return "unfinished"
        if failed and self.changed:
            try:
                self.manager.undo()
                self.manager.clearRedo()
            except Exception:
                return "unfinished"
        return failed

    def leftContext(self, event):
        # An empty step is cancelled instead, and one inside another goes back with it.
        self.changed = event.UndoContextDepth == 0

    def enteredContext(self, event):
        # Inside another step, or with Undo locked, nothing here could go back on its own.
        self.alone = self.alone or event.UndoContextDepth == 1

    def other(self, _):
        pass

    undoActionAdded = actionUndone = actionRedone = allActionsCleared = redoActionsCleared = resetAll = other
    enteredHiddenContext = leftHiddenContext = cancelledContext = disposing = other


def run(writer, command, token=None, *, title="", moved=None, **asked):
    """The outcome, or the key or message that says what stopped the command.
    `moved` hears how much is written, out of how much; `asked` answers the
    questions a command from the menu may have."""
    saving = command in SAVE_WAIT
    actions = {
        "read": writer.read,
        "selected": writer.selected,
        "places": writer.places,
        "convert": writer.convert,
        "beside": writer.beside,
        "project": writer.project,
        "write": writer.apply,
        **asked,
    }
    if saving:
        actions = {"read": writer.read, "write": writer.apply}
    if command == "unlink":
        actions["unlink"] = writer.unlink
    if command == "typed":
        actions.update(texts=writer.texts, locate=writer.locate)
    ibis = ibis_command()
    if ibis is None:
        return None, "no-ibis"
    done, failed = None, None
    step = None
    request = {"command": command}
    if command == "insert":
        request["token"] = token

    def start():
        return subprocess.Popen(
            [ibis, "libreoffice", "edit"], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, **hidden())

    try:
        key = executable(ibis)
        borrowed = borrow(key)
        process = borrowed or start()
    except OSError:
        borrow(None)
        return None, "no-ibis"

    def wait(first=True):
        timer = threading.Timer(SAVE_WAIT[command][0 if first else 1] if saving else DEADLINE, process.kill)
        timer.daemon = True
        timer.start()
        return timer

    def begin():
        send(process, request)
        replies = frames(process.stdout)
        return chain([next(replies)], replies)

    retried = False
    watchdog = wait()
    try:
        try:
            messages = begin()
        except (OSError, EOFError, StopIteration):
            if not borrowed:
                raise
            # The pipe can accept the request just before the helper dies.
            watchdog.cancel()
            finish(process)
            process = start()
            watchdog = wait()
            retried = True
            messages = begin()
        if saving:
            watchdog.cancel()
            watchdog = wait(False)
        for message in messages:
            # Only Ibis is on the clock, not the person with a question or Writer with a long paper.
            pause = not saving or "action" in message
            if pause:
                watchdog.cancel()
            if "moved" in message:
                if moved is not None:
                    moved(*message["moved"])
            elif "action" in message:
                editing = message.pop("corrected", False)
                if step is None and message["action"] in ("convert", "write", "unlink"):
                    # A late insert gets no actions and leaves Undo alone.
                    step = Step(writer.document, WORDS["step-change"] if editing else title)
                    if (saving or command == "typed") and not step.alone:
                        failed = "failed"
                        break
                name = message.pop("action")
                try:
                    # The window stays free while the person answers a question.
                    with nullcontext() if name in asked else writer.still():
                        reply = {"result": actions[name](**message)}
                except WriterError as error:
                    reply = {"error": str(error)}
                except Exception as error:
                    # UNO errors can quote the document; only their kind goes back.
                    reply = {"error": type(error).__name__}
                if name in asked:
                    writer.survey = None  # The document may be another by now.
                send(process, reply)
            elif "failed" in message:
                failed = message["failed"]
                # The first helper may have claimed the token before it died.
                if retried and failed == "no-citation":
                    failed = "unfinished"
                break
            elif "done" in message:
                done = {**message["done"], "corrected": message.get("corrected"), "told": message.get("told")}
                if command == "change":
                    done["correction"] = message.get("correction")
                break
            if pause:
                watchdog = wait(False)
        else:
            failed = "failed"
    except Exception:
        failed = "failed"
        with suppress(OSError):
            process.kill()
    finally:
        watchdog.cancel()
        if step:
            if not failed and command != "to-word":
                remember_list(writer.document, step)
            failed = step.end(failed)
        if done and command == "insert":
            # Only now is the citation there to stay, and the picker may say so.
            with suppress(Exception):
                send(process, {"closed": not failed})
        if failed or not park(key, process):
            finish(process)
    return done, failed


class Lent:
    """The citations as Word fields while a Word file is written, then as they were.
    `failed` says what stopped it, when the file gets them as plain text, and
    `left` holds the codes of those that are plain text there."""

    def __init__(self, document):
        self.document = document
        self.modified = document.isModified()
        controller = document.getCurrentController()
        self.selection = controller.getSelection() if controller else None
        self.writer = Writer(document)
        self.writer.lending = "ibis-" + secrets.token_hex(8)
        document.lockControllers()
        try:
            if document.getUndoManager().isLocked():  # Undo is what puts the document back.
                self.failed = "unfinished"
                return
            self.failed = None if save_plan(self.writer, "to-word") else "failed"
            if self.failed:
                self.writer.give_back()  # Plain text in the file, and no half of it.
        except Exception:
            self.failed = "failed"

    @property
    def left(self):
        return self.writer.left

    def give_back(self, modified=None):
        """Whether the document could not be put back as it was."""
        kept = True
        try:
            kept = self.writer.give_back()
            if self.selection is not None:
                self.document.getCurrentController().select(self.selection)
        finally:
            self.document.unlockControllers()
            self.document.setModified(kept or (self.modified if modified is None else modified))
        return kept
