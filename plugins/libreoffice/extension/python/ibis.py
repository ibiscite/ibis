# SPDX-License-Identifier: MIT
"""The Ibis menu in Writer, and the door the Ibis picker comes in by."""

from contextlib import contextmanager
import subprocess
from urllib.parse import unquote

from com.sun.star.awt.MessageBoxResults import YES
from com.sun.star.awt.PosSize import POS
from com.sun.star.io import IOException
from com.sun.star.ui.dialogs.TemplateDescription import FILESAVE_AUTOEXTENSION
from ibis_build import WORDS
from ibis_session import Lent, Step, hidden, ibis_command, message_box, once, run, watch_front
from ibis_writer import Writer, WriterError, from_word, property_value, remember


def say(text):
    message_box(XSCRIPTCONTEXT.getComponentContext(), XSCRIPTCONTEXT.getDocument(), text)  # noqa: F821 (given by LibreOffice)


def ask(text):
    return message_box(XSCRIPTCONTEXT.getComponentContext(), XSCRIPTCONTEXT.getDocument(), text, question=True) == YES  # noqa: F821


def open_texts():
    components = XSCRIPTCONTEXT.getDesktop().getComponents().createEnumeration()  # noqa: F821
    texts = []
    while components.hasMoreElements():
        component = components.nextElement()
        if component.supportsService("com.sun.star.text.TextDocument"):
            texts.append(component)
    return texts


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
            texts = open_texts()
            document = texts[0] if len(texts) == 1 else None
    if document is None or not document.supportsService(text):
        return None
    return document


def dialog(title, entries, caption, selected=None):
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

    control("label", "FixedText", 8, 7, 224, Label=WORDS[caption])
    control("value", "ListBox", 8, 23, 224, Dropdown=True, StringItemList=tuple(entries))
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
        if not window.execute() or value.getSelectedItemPos() < 0:
            raise WriterError("cancelled")
        return value.getSelectedItemPos()
    finally:
        window.dispose()


@contextmanager
def working(document, title):
    """Says in Writer's status bar what Ibis is doing and how far it is: Writer
    answers to nothing else until it is done, which takes seconds in a long paper."""
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821
    # Without the first True it would take clicks and keys in the middle of a change.
    # The bar shows only as long as its factory is kept.
    factory = context.ServiceManager.createInstanceWithArgumentsAndContext(
        "com.sun.star.task.StatusIndicatorFactory", (document.getCurrentController().getFrame(), True, False), context)
    bar = factory.createStatusIndicator()
    bar.start(f"Ibis: {title}…", 100)
    try:
        # GTK paints only between events. The command has not begun, so here they do no harm;
        # there the words then stay and the bar stands still.
        context.ServiceManager.createInstanceWithContext("com.sun.star.awt.Toolkit", context).processEventsToIdle()
        # The last tenth is Writer's, which puts the citations into the document.
        yield lambda done, total: bar.setValue(90 * done // max(1, total))
    finally:
        bar.end()


def edit(command, *args):
    """Whether the command went through."""
    document = writer_document()
    ibis = ibis_command()
    if command == "insert" and (document is None or ibis is None):
        # The picker waits for this to claim its citation; unclaimed, it pastes it.
        return False
    if document is None:
        say(WORDS["open-first"])
        return False
    if ibis is None:
        say(WORDS["no-ibis"])
        return False
    title = WORDS["step-" + ("refresh" if command == "restore" else command)]
    with working(document, title) as moved:
        writer = Writer(document, live=True)
        with writer.still():
            survey = writer.look_over()
        # Text pasted from a Word file brings Word's fields with it.
        pasted = from_word(document, survey.word)
        answer = lambda: run(  # noqa: E731
            writer, command, *args, title=title, moved=moved, dialog=dialog,
            confirm_zotero=lambda: ask(WORDS["adopt-zotero"]))
        # Edit Citation changes nothing before the picker answers, unless the cursor is in one of these.
        done, failed = answer() if command == "change" else (None, None)
        if command != "change" or pasted and failed == "not-in-citation":
            step = Step(document, title) if pasted else None
            failed = "failed"
            try:
                done, failed = run(writer, "to-writer", title=title) if pasted else (None, None)
                if not failed:
                    done, failed = answer()
            finally:
                if step:
                    failed = step.end(failed)
                remember(document)
    # Nothing waited from the picker: it took its citation back and pasted it.
    if failed in ("no-citation", "cancelled") or failed == "no-ibis" and command == "insert":
        return False
    # A new citation says what stays as it is only once in a document.
    new = command == "insert" and not (done or {}).get("corrected")
    if failed:
        say(WORDS.get(failed, WORDS["failed"]))
    elif done.get("outdated"):
        say(WORDS["library-kept"])
    elif done.get("unresolved"):
        say(done["unresolved"])
    elif done.get("held") and (once(document, "kept-held") or not new):
        say(WORDS["kept-held"])
    elif done.get("edited") and command == "refresh":
        if ask(WORDS["restore-edited"]):
            edit("restore")
    elif done.get("edited") and (once(document, "kept-edited") or not new):
        say(WORDS["kept-edited"])
    # Writer pastes a copied citation as text only, and the same words may be typed.
    elif survey.copied and (command == "refresh" or any([once(document, text) for text in survey.copied])):
        say(WORDS["copied"])
    return not failed


# The Ibis picker sends a citation here, with the time of its Return and how many
# windows LibreOffice had then (0 for unknown), and `ibis` holds what it chose. It belongs in the document that was in front then: with
# another one there since, it stays unclaimed and the picker keeps it.
def insert(*args):
    # What the URL names comes last, after anything of LibreOffice's own.
    token, pressed, windows = args[-3:] if len(args) > 2 else (None, "", "")
    front = watch_front(XSCRIPTCONTEXT.getComponentContext(), writer_document())  # noqa: F821
    if not (isinstance(token, str) and len(token) == 32 and token.isalnum() and str(pressed + windows).isdecimal()):
        return
    pressed = int(pressed)
    # Nobody knows which one was in front before the add-on was there to see it:
    # with several open, or fewer windows than at Return, it may be another one.
    now_open = XSCRIPTCONTEXT.getDesktop().getFrames().getCount()  # noqa: F821
    late = front.started >= pressed
    if front.moved_since(pressed) or late and (len(open_texts()) > 1 or int(windows) > now_open):
        return
    edit("insert", token)


def add_bibliography(*_):
    edit("bibliography")


# Opens the picker on the citation at the cursor; its Enter comes back through `insert`.
def change_citation(*_):
    if edit("change"):
        open_picker()


def restyle(*_):
    edit("restyle")


def refresh(*_):
    edit("refresh")


def refresh_library(*_):
    edit("refresh-library")


# File › Save a Copy does not say which format it wrote, so Ibis offers its own.
def save_for_word(*_):
    document = writer_document()
    if document is None:
        say(WORDS["open-first"])
        return
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821
    picker = context.ServiceManager.createInstanceWithContext("com.sun.star.ui.dialogs.FilePicker", context)
    picker.initialize((FILESAVE_AUTOEXTENSION,))
    picker.setTitle(WORDS["save-for-word"].rstrip("…"))
    picker.appendFilter("Word (.docx)", "*.docx")
    folder, _, name = document.getURL().rpartition("/")
    if folder:
        picker.setDisplayDirectory(folder)
    picker.setDefaultName(unquote(name or document.getTitle()).rsplit(".", 1)[0] + ".docx")
    if not picker.execute():
        return
    lent = Lent(document)
    failed = lent.failed and WORDS["failed"]
    try:
        if not failed:
            document.storeToURL(picker.getSelectedFiles()[0], (
                property_value("FilterName", "MS Word 2007 XML"), property_value("Overwrite", True)))
    except IOException:
        failed = WORDS["not-saved"]
    finally:
        unfinished = lent.give_back()
    if failed or unfinished or lent.left:
        say(failed or WORDS["unfinished" if unfinished else "word-held"])


# Opens the Ibis picker over Writer; its Enter comes back through `insert`.
def add_citation(*_):
    if writer_document() is None:
        say(WORDS["open-first"])
        return
    open_picker()


def open_picker():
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


g_exportedScripts = (add_citation, add_bibliography, change_citation, refresh, refresh_library, insert, restyle, save_for_word)
