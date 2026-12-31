# SPDX-License-Identifier: MIT
"""The Ibis menu in Writer, and the door the Ibis picker comes in by."""

from contextlib import contextmanager
import hashlib
import json
import os
import re
import secrets
import subprocess
from urllib.parse import unquote, urlsplit
from urllib.request import url2pathname

import unohelper
from com.sun.star.awt import XActionListener, XItemListener, XTextListener
from com.sun.star.awt.MessageBoxResults import YES
from com.sun.star.awt.PosSize import POS
from com.sun.star.io import IOException
from com.sun.star.lang import DisposedException
from com.sun.star.ui.dialogs.TemplateDescription import FILESAVE_AUTOEXTENSION
from ibis_build import WORDS
from ibis_session import Lent, Step, hidden, ibis_command, message_box, once, run, watch_front
from ibis_writer import Writer, WriterError, from_word, has_marks, property_value, read_prefs, remember


def say(text):
    message_box(XSCRIPTCONTEXT.getComponentContext(), XSCRIPTCONTEXT.getDocument(), text)  # noqa: F821 (given by LibreOffice)


def kept_words(causes):
    """Why citations stay as they are: each reason once, and all of them for one without a name."""
    return [WORDS[f"kept-held-{cause}" if cause else "kept-held"] for cause in sorted(set(causes), key=str)]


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


class Dialog:
    """A dialog of Ibis's own, in the middle of the document's window."""

    def __init__(self, title, width, height, confirm="apply"):
        self.model = self.create("UnoControlDialogModel")
        self.model.Title, self.model.Width, self.model.Height = WORDS[title], width, height
        self.window = self.create("UnoControlDialog")
        for x, name, options in (
                (width - 139, "cancel", {"PushButtonType": 2, "DefaultButton": confirm != "apply"}),
                (width - 70, confirm, {"PushButtonType": 1, "DefaultButton": confirm == "apply"})):
            self.add(name, "Button", x, height - 23, 62, Label=WORDS[name], **options)

    @staticmethod
    def create(kind):
        context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821
        return context.ServiceManager.createInstanceWithContext("com.sun.star.awt." + kind, context)

    def add(self, name, kind, x, y, width, height=15, **options):
        item = self.model.createInstance("com.sun.star.awt.UnoControl" + kind + "Model")
        item.PositionX, item.PositionY, item.Width, item.Height = x, y, width, height
        for key, value in options.items():
            setattr(item, key, value)
        self.model.insertByName(name, item)

    def control(self, name):
        return self.window.getControl(name)

    def run(self, prepare, answer):
        """The `answer` once the person chose Apply. `prepare` runs when the controls are there."""
        try:
            self.window.setModel(self.model)
            parent = writer_document().getCurrentController().getFrame().getContainerWindow()
            self.window.createPeer(self.create("Toolkit"), parent)
            # A new dialog opens in the window's corner; LibreOffice's own open in the middle.
            outer, inner = parent.getPosSize(), self.window.getPosSize()
            self.window.setPosSize(max(0, (outer.Width - inner.Width) // 2), max(0, (outer.Height - inner.Height) // 2),
                                   0, 0, POS)
            prepare()
            if not self.window.execute():
                raise WriterError("cancelled")
            return answer()
        finally:
            self.window.dispose()


def dialog(styles, languages, selected):
    shown = Dialog("step-restyle", 300, 169)
    languages[0] = WORDS["style-language"]
    for y, name, entries in ((7, "style", styles), (42, "language", languages)):
        shown.add(name + "-label", "FixedText", 8, y, 284, Label=WORDS[name])
        shown.add(name, "ListBox", 8, y + 14, 284, Dropdown=True, StringItemList=tuple(entries))
    checks = ("include_url", "journal_abbreviations", "delay_updates")
    for index, name in enumerate(checks):
        shown.add(name, "CheckBox", 8, 77 + index * 21, 284, 20,
                  Label=WORDS[name], MultiLine=True, State=int(selected[name]))

    def prepare():
        for name in ("style", "language"):
            shown.control(name).selectItemPos(selected[name], True)
        shown.control("style").setFocus()

    def answer():
        choices = {name: shown.control(name).getSelectedItemPos() for name in ("style", "language")}
        if -1 in choices.values():
            raise WriterError("cancelled")
        return {**choices, **{name: bool(shown.control(name).getState()) for name in checks}}

    return shown.run(prepare, answer)


class Wording:
    """The person's own words for the entries of a bibliography: `None` for
    what the style writes, and empty for an entry left out."""

    def __init__(self, entries):
        self.entries = entries
        self.own = [own for _, _, own in entries]

    def text(self, index):
        return self.entries[index][1] if self.own[index] is None else self.own[index]

    def write(self, index, text):
        # An entry is one paragraph, also when it is typed or pasted in lines.
        text = re.sub(r"\s*[\r\n\t]+\s*", " ", text)
        self.own[index] = None if text == self.entries[index][1] else text if text.strip() else ""

    def listed(self):
        return tuple(self.text(index) or WORDS["left-out"].format(entry=entry[1])
                     for index, entry in enumerate(self.entries))

    def can_omit(self, index):
        """A bibliography without any entry can't be written."""
        return any(self.text(other) for other in range(len(self.own)) if other != index)

    def changes(self):
        return {uri: own for (uri, _, before), own in zip(self.entries, self.own) if own != before}


class Heard(unohelper.Base, XActionListener, XItemListener, XTextListener):
    def __init__(self, act):
        self.actionPerformed = self.itemStateChanged = self.textChanged = lambda _: act()

    def disposing(self, _):
        pass


def entries_dialog(entries):
    """What the person changed about the entries of the bibliography."""
    words = Wording(entries)
    shown = Dialog("step-entries", 320, 214)
    shown.add("entries", "ListBox", 8, 8, 304, 96, StringItemList=words.listed())
    shown.add("label", "FixedText", 8, 110, 304, 10, Label=WORDS["entry-text"])
    shown.add("text", "Edit", 8, 122, 304, 42, MultiLine=True, VScroll=True)
    for x, name in ((8, "omit-entry"), (94, "restore-entry")):
        shown.add(name, "Button", x, 168, 82, Label=WORDS[name])
    at, busy = 0, False

    def show(text=True):
        """Its own changes to the controls are not the person's."""
        nonlocal busy
        busy = True
        model = shown.model.getByName("entries")
        if tuple(model.StringItemList) != words.listed():
            model.StringItemList = words.listed()
        if shown.control("entries").getSelectedItemPos() != at:
            shown.control("entries").selectItemPos(at, True)
        if text:
            shown.control("text").setText(words.text(at))
        omitted = not words.text(at)
        shown.control("omit-entry").setEnable(not omitted and words.can_omit(at))
        shown.control("restore-entry").setEnable(words.own[at] is not None)
        shown.control("apply").setEnable(not omitted or words.can_omit(at))
        busy = False

    def select():
        nonlocal at
        chosen = shown.control("entries").getSelectedItemPos()
        if not busy and chosen >= 0:
            at = chosen
            show()

    def typed():
        if not busy:
            words.write(at, shown.control("text").getText())
            show(text=False)

    def put(own):
        words.own[at] = own
        show()
        # The button pressed is off now, and Cancel would be next in line for Enter.
        shown.control("entries").setFocus()

    def prepare():
        shown.control("entries").addItemListener(Heard(select))
        shown.control("text").addTextListener(Heard(typed))
        shown.control("omit-entry").addActionListener(Heard(lambda: put("")))
        shown.control("restore-entry").addActionListener(Heard(lambda: put(None)))
        show()
        shown.control("entries").setFocus()

    return shown.run(prepare, words.changes)


class Review:
    """The typed citations found, which of them to repair and as which work."""

    def __init__(self, rows):
        self.rows = rows
        self.picks = [[reference["pick"] for reference in row["references"]] for row in rows]
        self.ticked = [row["ticked"] for row in rows]

    def can(self, at):
        """A citation needs a work for every reference, and some need them to differ."""
        row, picks = self.rows[at], self.picks[at]
        if not row["can"] or None in picks:
            return False
        works = [reference["works"][pick][0] for reference, pick in zip(row["references"], picks)]
        return not row["distinct"] or len(set(works)) == len(works)

    def tick(self, at, on):
        self.ticked[at] = on and self.can(at)

    def pick(self, at, reference, work):
        self.picks[at][reference] = work
        self.tick(at, self.ticked[at])

    def picked(self, at):
        """Whether the works are the ones the row was shown with."""
        return self.picks[at] == [reference["pick"] for reference in self.rows[at]["references"]]

    def unchanged(self):
        return self.ticked == [row["ticked"] for row in self.rows] and all(map(self.picked, range(len(self.rows))))

    def listed(self):
        """Each citation, with the other words it would become."""
        return tuple(("\u2611 " if ticked else "\u2610 ") + row["text"]
                     + (f" \u2192 {row['becomes']}" if row["becomes"] and self.picked(at) else "")
                     for at, (row, ticked) in enumerate(zip(self.rows, self.ticked)))

    def notes(self, at):
        row = self.rows[at]
        return "\n".join([*row["notes"], *([row["says"]] if row["says"] and self.picked(at) else [])])

    def answer(self):
        return {"ticked": [at for at, ticked in enumerate(self.ticked) if ticked], "picks": self.picks}


def typed_dialog(rows, changes, message):
    """What the person ticked among the typed citations, and the works they picked."""
    review = Review(rows)
    shown = Dialog("step-typed", 320, 262, "typed-repair")
    shown.add("rows", "ListBox", 8, 8, 304, 88, StringItemList=review.listed())
    shown.add("include", "CheckBox", 8, 101, 304, 12)
    shown.add("notes", "FixedText", 8, 116, 304, 38, MultiLine=True)
    shown.add("reference-label", "FixedText", 8, 156, 90, 10, Label=WORDS["typed-reference"])
    shown.add("reference", "ListBox", 8, 167, 90, Dropdown=True)
    shown.add("work-label", "FixedText", 104, 156, 208, 10, Label=WORDS["typed-pick"])
    shown.add("work", "ListBox", 104, 167, 208, Dropdown=True)
    shown.add("changes", "FixedText", 8, 188, 304, 44, MultiLine=True)
    # The first one to look at, once the person has been told of it.
    at = next((index for index, row in enumerate(rows) if message and row["says"]), 0)
    part, busy = 0, False

    def show():
        """Its own changes to the controls are not the person's."""
        nonlocal busy
        busy = True
        model, row = shown.model.getByName, rows[at]
        if tuple(model("rows").StringItemList) != review.listed():
            model("rows").StringItemList = review.listed()
        if shown.control("rows").getSelectedItemPos() != at:
            shown.control("rows").selectItemPos(at, True)
        model("include").Label = row["label"].replace("~", "~~")
        model("include").State = int(review.ticked[at])
        shown.control("include").setEnable(review.can(at))
        model("notes").Label = review.notes(at)
        references = row["references"]
        for name, items, chosen, needed in (
                ("reference", [reference["text"] for reference in references], part, len(references) > 1),
                ("work", [label for _, label in references[part]["works"]], review.picks[at][part],
                 row["can"] and (len(references[part]["works"]) > 1 or review.picks[at][part] is None))):
            model(name).StringItemList = tuple(items)
            if chosen is not None:
                shown.control(name).selectItemPos(chosen, True)
            shown.control(name).setEnable(needed)
        count = sum(review.ticked)
        model("typed-repair").Label = WORDS["typed-repair"].replace("{count}", str(count))
        shown.control("typed-repair").setEnable(count > 0)
        # The count is of what the dialog opened with. Ibis counts again before it writes.
        model("changes").Label = "\n".join(filter(None, [message, changes])) if review.unchanged() else ""
        busy = False

    def chosen(name):
        return -1 if busy else shown.control(name).getSelectedItemPos()

    def select():
        nonlocal at, part
        if (row := chosen("rows")) >= 0:
            at, part = row, 0
            show()

    def refer():
        nonlocal part
        if (reference := chosen("reference")) >= 0:
            part = reference
            show()

    def pick():
        if (work := chosen("work")) >= 0:
            review.pick(at, part, work)
            show()

    def tick():
        if not busy:
            review.tick(at, bool(shown.control("include").getState()))
            show()

    def prepare():
        for name, act in (("rows", select), ("reference", refer), ("work", pick), ("include", tick)):
            shown.control(name).addItemListener(Heard(act))
        show()
        shown.control("rows").setFocus()

    return shown.run(prepare, review.answer)


@contextmanager
def working(document, title):
    """Says in Writer's status bar what Ibis is doing and how far it is: Writer
    answers to nothing else until it is done, which takes seconds in a long paper."""
    context = XSCRIPTCONTEXT.getComponentContext()  # noqa: F821
    watch_front(context, document)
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


def edit(command, *args, **where):
    """Whether the command went through."""
    try:
        return edit_document(command, *args, **where)
    except DisposedException:
        return False


def edit_document(command, *args, document=None, correcting=False, approved=None, place=None):
    if document is None:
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
    step_name = "change" if correcting else "refresh" if command == "restore" else command
    title = WORDS["step-" + step_name]
    with working(document, title) as moved:
        writer = Writer(document, live=True, place=place)
        with writer.still():
            survey = writer.look_over()
        # Text pasted from a Word file brings Word's fields with it.
        # These two wait for the person's yes before they convert it.
        pasted = command not in ("restyle", "typed", "undo") and from_word(document, survey.word)
        answer = lambda: run(  # noqa: E731
            writer, command, *args, title=title, moved=moved, dialog=dialog, entries=entries_dialog, typed=typed_dialog,
            confirm_zotero=lambda: (approved is not None and approved == writer.snapshot)
            if command == "insert" else ask(WORDS["adopt-zotero"]))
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
        if failed == "kept-held":
            # Only what every held one has in common is surely what stopped this one.
            causes = {*survey.held.values(), *(["revision"] if survey.deleted else [])}
            say(*kept_words(causes if len(causes) == 1 else [None]))
        else:
            say(failed["message"] if isinstance(failed, dict) else WORDS.get(failed, WORDS["failed"]))
        return False
    if command == "change":
        return done.get("correction")
    # All of it in one message: each names something else to settle.
    told = [done["told"]] if done.get("told") else []
    if done.get("warning"):
        told.append(done["warning"])
    if done.get("outdated"):
        told.append(WORDS["library-kept"])
    if done.get("unresolved"):
        told.append(done["unresolved"])
    if done.get("held") and (once(document, "kept-held") or not new):
        told.extend(kept_words(left.get("cause") for left in done["left"] if left["reason"] == "held"))
    # Writer pastes a copied citation as text only, and the same words may be typed.
    if survey.copied and command != "typed" and (
            any([once(document, text) for text in survey.copied]) or command == "refresh"):
        told.append(WORDS["copied"])
    edited = done.get("edited")
    if edited and done.get("stale") and (once(document, "stale") or not new):
        told.append(done["stale"])
        once(document, "kept-edited")
        told.append(WORDS["kept-edited"])
    elif edited and (once(document, "kept-edited") or not new):
        told.append(WORDS["kept-edited"])
    # Undo takes a style back too, so it is said only with pages that no longer show.
    if done.get("unprinted") and done.get("style_back"):
        told.append(done["style_back"])
    if edited and command == "refresh":
        # The question says it too.
        if ask("\n\n".join([*(line for line in told if line != WORDS["kept-edited"]), WORDS["restore-edited"]])):
            edit("restore")
    elif told:
        say("\n\n".join(told))
    return True


# The Ibis picker sends a citation here, with the time of its Return, the time it
# opened and how many windows LibreOffice had then (0 for unknown), and `ibis`
# holds what it chose. It belongs in the document that was in front at both
# times: with another one there, it stays unclaimed and the picker keeps it.
def insert_for(*args):
    """Only Add Citation's own opening may insert into the document it saw."""
    if len(args) >= 5 and isinstance(args[-1], str) and re.fullmatch("[a-f0-9]{32}", args[-1]):
        insert(*args[:-1], opening=args[-1])


def insert(*args, opening=None):
    # What the URL names comes last, after anything of LibreOffice's own.
    token, pressed, opened, windows = args[-4:] if len(args) > 3 else (None, "", "", "")
    front = watch_front(XSCRIPTCONTEXT.getComponentContext(), writer_document())  # noqa: F821
    if not (isinstance(token, str) and len(token) == 32 and token.isalnum() and str(pressed + opened + windows).isdecimal()):
        return
    pressed = int(pressed)
    document = writer_document()
    seen = front.at(int(opened))
    # Nobody knows which one was in front before the add-on was there to see it:
    # with several open, or fewer windows than there were, it may be another one.
    now_open = XSCRIPTCONTEXT.getDesktop().getFrames().getCount()  # noqa: F821
    other = document and seen != document.RuntimeUID if seen else len(open_texts()) > 1 or int(windows) > now_open
    if other or front.moved_since(pressed):
        return
    # The picker has left, and the person may have typed on since Return.
    place = front.place(document, pressed)
    if opening is None:
        edit("insert", token, place=place)
        return
    if not active_model(document) or not front.opening:
        return
    expected, model, saved, correcting, approved = front.opening
    if opening == expected and document.RuntimeUID == model and saved_document(document) == saved:
        consent = {"approved": approved} if approved is not None else {}
        edit("insert", token, document=document, correcting=correcting, place=place, **consent)


def add_bibliography(*_):
    edit("bibliography")


# Opens the picker on the citation at the cursor; its Enter comes back through `insert`.
def change_citation(*_):
    document = writer_document()
    correction = edit("change", document=document)
    if correction and document and correction["document"] == document.RuntimeUID:
        launch(document, correction)


# The person's own words for an entry, or leaving it out.
def edit_bibliography(*_):
    edit("entries")


# The citations that came back as plain text, as from another word processor.
def find_citations(*_):
    edit("typed")


def unlink_dialog(text):
    shown = Dialog("unlink-title", 280, 84, "unlink-confirm")
    shown.add("message", "FixedText", 8, 8, 264, 48, Label=text, MultiLine=True)
    shown.run(lambda: shown.control("cancel").setFocus(), lambda: None)


def unlink(*_):
    document = writer_document()
    if document is None:
        say(WORDS["open-first"])
        return
    failed = None
    try:
        if document.isReadonly():
            raise WriterError("read-only")
        if not has_marks(document) and not from_word(document):
            raise WriterError("refusal-no-citations")
        text = WORDS["unlink-body"]
        if document.RecordChanges:
            text += "\n\n" + WORDS["unlink-tracked"]
        unlink_dialog(text)
        writer = Writer(document, context=XSCRIPTCONTEXT.getComponentContext())  # noqa: F821
        _, failed = run(writer, "unlink", title=WORDS["step-unlink"])
    except WriterError as error:
        failed = str(error)
    except Exception:
        failed = "failed"
    if failed and failed != "cancelled":
        say(WORDS[failed])


def restyle(*_):
    edit("restyle")


def undo_change(*_):
    edit("undo")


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


def active_model(document):
    """Bind even an untitled paper to the same open Writer model."""
    try:
        frame = XSCRIPTCONTEXT.getDesktop().getActiveFrame()  # noqa: F821
        controller = frame.getController() if frame else None
        return bool(document and document.RuntimeUID and controller and controller.getModel() == document)
    except (AttributeError, DisposedException):
        return False


def saved_document(document):
    """Only a saved local file can supply a history scope."""
    try:
        if not document.hasLocation():
            return None
        location = urlsplit(document.getLocation())
        if (location.scheme != "file" or location.netloc or location.query or location.fragment
                or not location.path.startswith("/") or location.path.startswith("//")):
            return None
        path = url2pathname(location.path)
        name = os.path.basename(path)
        if (not name or not os.path.isabs(path) or path.startswith(("//", "\\\\"))
                or "\ufffd" in path or not os.path.isfile(path)):
            return None
        return {"identity": hashlib.sha256(path.encode()).hexdigest(), "name": name}
    except (AttributeError, OSError, ValueError, DisposedException):
        return None


# Opens the Ibis picker over Writer; its Enter comes back through `insert`.
def add_citation(*_):
    document = writer_document()
    if document is None:
        say(WORDS["open-first"])
        return
    # An unreadable or changed field must never turn into an insertion.
    if Writer(document, live=True).on_citation():
        change_citation()
        return
    launch(document)


def launch(document, correction=None):
    front = watch_front(XSCRIPTCONTEXT.getComponentContext(), document)  # noqa: F821
    front.opening = None
    if not active_model(document):
        say(WORDS["open-first"])
        return
    saved = saved_document(document)
    token = secrets.token_hex(16)
    front.show(document.RuntimeUID)  # Writer's own news of it can come later.
    approved = None
    if has_marks(document):
        # The picker has no delivery deadline yet. Ask in Writer, and keep
        # the answer here, with this opening and the exact fields it covered.
        writer = Writer(document, live=True)

        def confirm():
            nonlocal approved
            if not ask(WORDS["adopt-zotero"]):
                return False
            approved = writer.snapshot
            return True

        _, failed = run(writer, "adoption", confirm_zotero=confirm)
        if failed:
            if failed != "cancelled":
                say(WORDS.get(failed, WORDS["failed"]) if isinstance(failed, str) else failed["message"])
            return
        if not active_model(document) or saved_document(document) != saved or front.opening:
            return
    front.opening = (token, front.document, saved, correction is not None, approved)
    properties = read_prefs(document.getDocumentProperties().getUserDefinedProperties())
    opening = {"token": token, "document": saved, "properties": properties}
    if correction:
        opening["correction"] = correction
    open_picker(opening)


def open_picker(opening):
    ibis = ibis_command()
    if ibis is None:
        say(WORDS["no-ibis"])
        return
    try:
        command = [ibis, "libreoffice", "open"]
        opened = subprocess.run(command, input=json.dumps(opening, ensure_ascii=False).encode(),
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=15, **hidden()).returncode == 0
    except subprocess.TimeoutExpired:
        opened = True
    except OSError:
        opened = False
    if not opened:
        say(WORDS["no-picker"])


g_exportedScripts = (add_citation, add_bibliography, change_citation, edit_bibliography, find_citations, unlink, refresh,
                     refresh_library, insert, insert_for, restyle, save_for_word)
