# SPDX-License-Identifier: MIT
"""The Ibis menu in Writer, and the door the Ibis picker comes in by.

Each command runs `ibis libreoffice edit`, which decides what to write and
asks this side, one bounded frame at a time, to read the document, place an empty
field, write fields or take a field out. Everything one command changes is
one step in Edit › Undo."""

import json
import os
import subprocess
import sys
import threading

from com.sun.star.awt.MessageBoxButtons import BUTTONS_OK, BUTTONS_YES_NO, DEFAULT_BUTTON_NO
from com.sun.star.awt.MessageBoxResults import YES
from com.sun.star.awt.MessageBoxType import INFOBOX, QUERYBOX
from com.sun.star.awt.PosSize import POS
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


def message_box(text, question=False):
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821 (given by LibreOffice)
    toolkit = context.ServiceManager.createInstanceWithContext("com.sun.star.awt.Toolkit", context)
    document = XSCRIPTCONTEXT.getDocument()  # noqa: F821
    try:
        parent = document.getCurrentController().getFrame().getContainerWindow()
    except AttributeError:
        parent = toolkit.getDesktopWindow()
    kind, buttons = (QUERYBOX, BUTTONS_YES_NO | DEFAULT_BUTTON_NO) if question else (INFOBOX, BUTTONS_OK)
    return toolkit.createMessageBox(parent, kind, buttons, WORDS["title"], text).execute()


def say(text):
    message_box(text)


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


def dialog(title, entries=None, caption=None, selected=None, label=None, term=None, text=""):
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821

    def create(kind):
        return context.ServiceManager.createInstanceWithContext("com.sun.star.awt." + kind, context)

    model = create("UnoControlDialogModel")
    model.Title, model.Width, model.Height = WORDS[title], 240, 76

    def control(name, kind, x, y, width, **options):
        item = model.createInstance("com.sun.star.awt.UnoControl" + kind + "Model")
        item.PositionX, item.PositionY, item.Width, item.Height = x, y, width, 15
        for key, value in options.items():
            setattr(item, key, value)
        model.insertByName(name, item)

    control("label", "FixedText", 8, 7, 224, Label=label or WORDS[caption or title])
    if entries:
        control("value", "ListBox", 8, 23, 224, Dropdown=True, StringItemList=tuple(entries))
    else:
        control("term", "FixedText", 8, 25, 72, Label=WORDS["locator-" + term])
        control("value", "Edit", 81, 23, 151, Text=text)
    control("cancel", "Button", 101, 53, 62, Label=WORDS["cancel"], PushButtonType=2)
    control("apply", "Button", 170, 53, 62, Label=WORDS["apply"], PushButtonType=1, DefaultButton=True)
    window = create("UnoControlDialog")
    try:
        window.setModel(model)
        parent = writer_document().getCurrentController().getFrame().getContainerWindow()
        window.createPeer(create("Toolkit"), parent)
        # A new dialog opens in the window's corner; LibreOffice's own open in the middle.
        outer, inner = parent.getPosSize(), window.getPosSize()
        window.setPosSize(max(0, (outer.Width - inner.Width) // 2), max(0, (outer.Height - inner.Height) // 2),
                          0, 0, POS)
        value = window.getControl("value")
        if selected is not None:
            value.selectItemPos(selected, True)
        value.setFocus()
        if not window.execute() or entries and value.getSelectedItemPos() < 0:
            raise WriterError("cancelled")
        return value.getSelectedItemPos() if entries else value.getText()
    finally:
        window.dispose()


def frames(stream):
    while header := stream.readline(80):
        if not header.startswith(b"Content-Length: ") or stream.read(2) != b"\r\n":
            raise ValueError
        size = int(header.split(b":")[1])
        if not 0 < size <= MAX_FRAME:
            raise ValueError
        yield json.loads(stream.read(size))


def edit(command, *args):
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
        "confirm_zotero": lambda: message_box(WORDS["adopt-zotero"], question=True) == YES,
        "selected": writer.selected,
        "dialog": dialog,
        "places": writer.places,
        "convert": writer.convert,
        "placeholder": writer.placeholder,
        "remove": writer.remove,
        "write": writer.apply,
        "after": writer.after,
    }
    failed, warning = None, None
    undo = None
    try:
        process = subprocess.Popen(
            [ibis, "libreoffice", "edit", command, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, **hidden())
    except OSError:
        if command != "insert":
            say(WORDS["no-ibis"])
        return
    watchdog = threading.Timer(DEADLINE, process.kill)
    watchdog.start()
    try:
        for message in frames(process.stdout):
            if "action" in message:
                if undo is None and message["action"] in ("placeholder", "convert", "write"):
                    # A late insert gets no actions and leaves Undo alone.
                    manager = document.getUndoManager()
                    earlier = len(manager.getAllUndoActionTitles())
                    writer.undo_title = WORDS["step-" + command]
                    manager.enterUndoContext(writer.undo_title)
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
                warning = "library-kept" if done.get("outdated") else "embedded-kept" if done.get("unresolved") else None
                break
        else:
            failed = failed or "failed"
    except Exception:
        failed = "failed"
        process.kill()
    finally:
        try:
            process.stdin.close()
        except OSError:
            pass
        if process.wait() != 0 and failed is None:
            failed = "failed"
        watchdog.cancel()
        if undo is not None:
            undo.leaveUndoContext()
            # A change that stopped partway goes back as a whole. Writer keeps
            # no step for a command that had changed nothing yet.
            if failed and len(undo.getAllUndoActionTitles()) > earlier:
                try:
                    undo.undo()
                    undo.clearRedo()
                except Exception:
                    failed = "unfinished"
    # Nothing waited from the picker: it took its citation back and pasted it.
    if failed in ("no-citation", "cancelled"):
        return
    if failed:
        say(WORDS.get(failed, WORDS["failed"]))
    elif warning:
        say(WORDS[warning])


# The Ibis picker sends a citation here, and `ibis` holds what it chose.
def insert(*args):
    if args and isinstance(args[-1], str) and len(args[-1]) == 32 and args[-1].isalnum():
        edit("insert", args[-1])


def add_bibliography(*_):
    edit("bibliography")


def locator(*_):
    edit("locator")


def restyle(*_):
    edit("restyle")


def refresh(*_):
    edit("refresh")


def refresh_library(*_):
    edit("refresh-library")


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


g_exportedScripts = (add_citation, add_bibliography, refresh, refresh_library, insert, locator, restyle)
