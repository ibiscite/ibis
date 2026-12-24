# SPDX-License-Identifier: MIT
"""Citations stay live between Writer and Word. LibreOffice runs this job when
a document is opened or saved (Jobs.xcu): a Word file's fields become Writer's
marks in the open document, and are fields again in the Word file it saves."""

from itertools import count
from pathlib import Path
import shutil
from zipfile import BadZipFile, ZipFile

import uno
import unohelper
from com.sun.star.document import XDocumentEventListener
from com.sun.star.lang import XServiceInfo
from com.sun.star.task import XJob
from ibis_build import FORMATS, WORDS
from ibis_session import Lent, message_box, once, run
from ibis_writer import Writer, from_word, has_marks, says_marks

NAME = "org.ibiscite.ibis.Files"
lent = {}  # What each document has lent to the file being saved, by the document's id.


def shown(context, document):
    # A second window comes later, and what was pasted meanwhile can wait for a command.
    if document.isReadonly() or document.getUndoManager().isUndoPossible() or not from_word(document):
        return
    # Opening is no change of the person's to save or undo.
    modified = document.isModified()
    _, failed = run(Writer(document), "to-writer")
    document.getUndoManager().clear()
    document.setModified(modified)
    if not modified:
        document.addDocumentEventListener(FirstLayout())
    if failed:
        message_box(context, document, WORDS["file-kept"])


class FirstLayout(unohelper.Base, XDocumentEventListener):
    """Writer lays the converted text out later, and counts that as a change."""

    def documentEventOccured(self, event):
        if event.EventName == "OnLayoutFinished":
            event.Source.removeDocumentEventListener(self)
            if not event.Source.getUndoManager().isUndoPossible():
                event.Source.setModified(False)

    def disposing(self, source):
        pass


def saving(context, document):
    if format_of(document) == "word" and says_marks(document):
        held = lent[document.RuntimeUID] = Lent(document)
        # Writer writes the file now whatever happened, over the last one that was live.
        held.beside = keep(document) if held.failed else None


def is_live(path):
    """Whether a Word file holds citations as fields."""
    try:
        with ZipFile(path) as file:
            return any(b"ZOTERO_" in file.read(name) for name in file.namelist()
                       if name.startswith("word/") and name.endswith(".xml"))
    except BadZipFile:
        return b"ZOTERO_" in path.read_bytes()


def keep(document):
    """A copy of the document's file beside it, if that has live citations."""
    try:
        path = Path(uno.fileUrlToSystemPath(document.getURL()))
        if not is_live(path):
            return None
        for number in count(1):
            beside = path.with_name(f"{path.stem} (live citations{f' {number}' if number > 1 else ''}){path.suffix}")
            if not beside.exists():
                shutil.copy2(path, beside)
                return beside if is_live(beside) else None
    except Exception:  # It is not on this computer, or its folder takes no new file.
        return None


def saved(context, document, modified=False):
    held = lent.pop(document.RuntimeUID, None)
    if held is None:
        # Said when the person chose the format too, but not for a file that came in it.
        if not modified and format_of(document) is None and has_marks(document) and once(document, "format-plain"):
            message_box(context, document, WORDS["format-plain"])
        return
    unfinished = held.give_back(modified)
    if held.failed and not modified:
        beside = f"\n\n{WORDS['word-beside']}\n{held.beside}" if held.beside else ""
        message_box(context, document, WORDS["word-plain"] + beside)
    elif held.left and not modified:
        message_box(context, document, WORDS["word-held"])
    elif unfinished:
        message_box(context, document, WORDS["unfinished"])


def saved_as(context, document):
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
