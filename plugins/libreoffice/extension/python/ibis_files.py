# SPDX-License-Identifier: MIT
"""Citations stay live between Writer and Word. LibreOffice runs this job when
a document is opened or saved (Jobs.xcu): a Word file's fields become Writer's
marks in the open document, and are fields again in the Word file it saves."""

from html import unescape
from itertools import count
from pathlib import Path
import re
import shutil
from zipfile import BadZipFile, ZipFile

import uno
import unohelper
from com.sun.star.lang import XServiceInfo
from com.sun.star.task import XJob
from ibis_build import FORMATS, WORDS
from ibis_session import Lent, message_box, once, remember_list, run, update_list, watch_front
from ibis_writer import WORD_CODE, Writer, from_word, has_marks, parameters, says_marks

NAME = "org.ibiscite.ibis.Files"
notices = {}  # Tell the person only after Writer has saved the file.
lent = {}  # What each document has lent to the file being saved, by the document's id.


def shown(context, document):
    # A second window comes later, and what was pasted meanwhile can wait for a command.
    if document.isReadonly() or document.getUndoManager().isUndoPossible():
        return
    if not from_word(document):
        if remember_list(document):
            # Even without a menu command, retire the fingerprints on unload.
            watch_front(context, document)
        return
    watch_front(context, document)
    # Opening is no change of the person's to save or undo.
    modified = document.isModified()
    _, failed = run(Writer(document), "to-writer")
    # Writer counts laying out the converted text as a change. Asked for the
    # pages it does so now, not at some later moment.
    document.getCurrentController().PageCount
    document.getUndoManager().clear()
    document.setModified(modified)
    if failed:
        message_box(context, document, WORDS["file-kept"])
    else:
        # Conversion restored the fields, but did not refresh the list.
        remember_list(document)


def before_save(context, document):
    # An unreadable document must not stop the save or its Word conversion.
    try:
        reason = update_list(document)
    except Exception:
        reason = "save-stale"
    if reason:
        notices[document.RuntimeUID] = reason
    else:
        notices.pop(document.RuntimeUID, None)


def report_save(context, document):
    reason = notices.pop(document.RuntimeUID, None)
    if reason and once(document, reason):
        message_box(context, document, WORDS[reason])


def saving(context, document):
    before_save(context, document)
    if format_of(document) == "word" and says_marks(document):
        held = lent[document.RuntimeUID] = Lent(document)
        # Writer writes the file now whatever happened, over the last one that was live.
        losing = ["ZOTERO_"] if held.failed else [sign(code) for code in held.left]
        held.beside = keep(document, losing) if losing else None


def sign(code):
    """What tells a field from the others in a file, however the program that wrote it did."""
    found = re.search(r'"citationID":"[^"]+"', code)
    return found[0] if found else "ZOTERO_BIBL" if "ZOTERO_BIBL" in code else code.strip()


def is_live(path, signs):
    """Whether a Word file holds any of these citations as fields."""
    texts = codes_in(path)
    return any(sign in text for sign in signs for text in texts)


def codes_in(path):
    """The text of a Word file with its fields' codes, or none if it can't be read, as with a password."""
    try:
        with ZipFile(path) as file:
            parts = [file.read(name).decode(errors="replace") for name in file.namelist()
                     if name.startswith("word/") and name.endswith(".xml")]
    except BadZipFile:
        parts = [re.sub(r"[\r\n]", "", path.read_bytes().decode("latin-1"))]
        if not parts[0].startswith("{\\rtf"):
            return []
    # Word cuts a long code into pieces.
    return [unescape(text) for part in parts for text in (part, re.sub(r"<[^>]*>", "", part))]


def lost(document, held):
    """Whether a citation lent to the file just saved came out as plain text there."""
    try:
        signs = {sign(parameters(field).getByName(WORD_CODE)) for field in held.writer.lent}
        texts = codes_in(Path(uno.fileUrlToSystemPath(document.getURL())))
    except Exception:  # The file is not on this computer.
        return False
    # Only an id or the bibliography's name reads the same in every kind of file.
    return bool(texts) and any(not any(code in text for text in texts) for code in signs
                               if code.startswith(('"citationID"', "ZOTERO_BIBL")))


def keep(document, losing):
    """A copy of the document's file beside it, if any the save is `losing` are live there."""
    try:
        path = Path(uno.fileUrlToSystemPath(document.getURL()))
        if not is_live(path, losing):
            return None
        for number in count(1):
            beside = path.with_name(f"{path.stem} (live citations{f' {number}' if number > 1 else ''}){path.suffix}")
            if not beside.exists():
                shutil.copy2(path, beside)
                return beside if is_live(beside, losing) else None
    except Exception:  # It is not on this computer, or its folder takes no new file.
        return None


def saved(context, document, modified=False):
    held = lent.pop(document.RuntimeUID, None)
    if modified:
        notices.pop(document.RuntimeUID, None)
    if held is None:
        report_save(context, document)
        # Said when the person chose the format too, but not for a file that came in it.
        if not modified and format_of(document) is None and has_marks(document) and once(document, "format-plain"):
            message_box(context, document, WORDS["format-plain"])
        return
    if not modified and not held.failed and lost(document, held):
        held.failed = "failed"
    # A file whose citations are all plain text is not the document: closing must still ask to save.
    unfinished = held.give_back(modified or bool(held.failed))
    if (held.failed or held.left) and not modified:
        beside = f"\n\n{WORDS['word-beside']}\n{held.beside}" if held.beside else ""
        message_box(context, document, WORDS["word-plain" if held.failed else "word-held"] + beside)
    elif unfinished:
        message_box(context, document, WORDS["unfinished"])
    report_save(context, document)


def saved_as(context, document):
    report_save(context, document)
    # Only now is the new format known, so the file is written once more.
    kept = format_of(document)
    if kept == "word" and says_marks(document):
        document.store()
    elif kept == "writer" and from_word(document):
        _, failed = run(Writer(document), "to-writer", title=WORDS["step-refresh"])
        if failed:
            message_box(context, document, WORDS["file-kept"])
        else:
            document.store()
    elif kept is None and (has_marks(document) or from_word(document)):
        once(document, "format-plain")
        message_box(context, document, WORDS["format-plain"])


def format_of(document):
    """Whose citations the document's file holds: "writer", "word" or none."""
    return FORMATS.get(next((prop.Value for prop in document.getArgs() if prop.Name == "FilterName"), None))


EVENTS = {
    "OnViewCreated": shown,
    "OnSave": saving,
    "OnSaveAs": before_save,
    "OnSaveDone": saved,
    "OnSaveFailed": lambda context, document: saved(context, document, modified=True),
    "OnSaveAsDone": saved_as,
}


class Files(unohelper.Base, XJob, XServiceInfo):
    def __init__(self, context):
        self.context = context

    def execute(self, arguments):
        told = {value.Name: value.Value for part in arguments if part.Name == "Environment" for value in part.Value}
        document = told.get("Model")
        if document is not None and document.supportsService("com.sun.star.text.TextDocument"):
            EVENTS[told["EventName"]](self.context, document)

    def getImplementationName(self):
        return NAME

    def supportsService(self, name):
        return name in self.getSupportedServiceNames()

    def getSupportedServiceNames(self):
        return ("com.sun.star.task.Job",)


g_ImplementationHelper = unohelper.ImplementationHelper()
g_ImplementationHelper.addImplementation(Files, NAME, ("com.sun.star.task.Job",))
