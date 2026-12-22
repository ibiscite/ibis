# SPDX-License-Identifier: MIT
"""One Writer document's Zotero citations: reference marks named with their
codes, a ZOTERO_BIBL text section, and ZOTERO_PREF_ document properties.

Both the headless runner (writer.py) and the Ibis add-on in Writer use this.
It only reads and changes the document; Ibis decides what to write."""

from contextlib import contextmanager
from functools import cmp_to_key
import secrets

import uno
import unohelper
from com.sun.star.beans import PropertyValue
from com.sun.star.beans.PropertyAttribute import REMOVABLE
from com.sun.star.document import XUndoAction
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK


CITATION = "ZOTERO_ITEM CSL_CITATION "
BIBLIOGRAPHY = "ZOTERO_BIBL "
PREF = "ZOTERO_PREF_"
TEXT = "com.sun.star.text."


# A catalogue key safe to show through either Writer adapter.
class WriterError(ValueError):
    pass


def property_value(name, value):
    prop = PropertyValue()
    prop.Name, prop.Value = name, value
    return prop


def entries(container):
    return (container.getByIndex(index) for index in range(container.getCount()))


def read_prefs(properties):
    return [[prop.Name, properties.getPropertyValue(prop.Name)]
            for prop in properties.getPropertySetInfo().getProperties()
            if prop.Name.startswith(PREF) and prop.Name[len(PREF):].isdecimal()]


def set_prefs(properties, prefs):
    for name, _ in read_prefs(properties):
        properties.removeProperty(name)
    for name, value in prefs:
        properties.addProperty(name, REMOVABLE, value)


class UndoPreferences(unohelper.Base, XUndoAction):
    # Writer does not record user-defined properties in its text undo.

    Title = ""  # The enclosing undo context supplies the localized title.

    def __init__(self, properties, before, after):
        self.properties = properties
        self.before = before
        self.after = after

    def undo(self):
        set_prefs(self.properties, self.before)

    def redo(self):
        set_prefs(self.properties, self.after)


class Writer:
    """`at` names a body paragraph for the headless runner; `live` puts new
    fields at the cursor in the document's window instead."""

    def __init__(self, document, at=None, live=False, context=None):
        self.document = document
        self.context = context or uno.getComponentContext()
        self.body = document.getText()
        self.at = at
        self.live = live
        self.properties = document.getDocumentProperties().getUserDefinedProperties()
        if live:
            self.controller = document.getCurrentController()
            view = self.controller.getViewCursor()
            self.selection = (view.getText(), view.getStart(), view.getEnd())

    @contextmanager
    def without_tracking(self):
        record_changes = self.document.RecordChanges
        try:
            self.document.RecordChanges = False
            yield
        finally:
            self.document.RecordChanges = record_changes

    def fields(self):
        notes = {}
        for prefix, collection in (("n", self.document.getFootnotes()), ("e", self.document.getEndnotes())):
            for index, note in enumerate(entries(collection), 1):
                notes[prefix, note.ReferenceId] = (index, note.getAnchor())

        located = []
        for prefix, contents in ((CITATION, self.document.getReferenceMarks()),
                                 (BIBLIOGRAPHY, self.document.getTextSections())):
            for code in contents.getElementNames():
                if not code.startswith(prefix):
                    continue
                obj = contents.getByName(code)
                anchor = obj.getAnchor()
                text = anchor.getText()
                story, note, position = "b", 0, anchor
                if text.supportsService(TEXT + "Endnote"):
                    story = "e"
                elif text.supportsService(TEXT + "Footnote"):
                    story = "n"
                if story != "b":
                    note, position = notes[story, text.ReferenceId]
                located.append((story, note, position, anchor, obj))

        def compare(left, right):
            order = self.body.compareRegionStarts(right[2], left[2])
            if order == 0 and left[:2] == right[:2]:
                order = left[3].getText().compareRegionStarts(right[3], left[3])
            return order

        counts = {}
        for story, note, _, anchor, obj in sorted(located, key=cmp_to_key(compare)):
            key = (story, note)
            counts[key] = counts.get(key, 0) + 1
            prefix = f"{story}{note}." if note else story
            yield {"id": f"{prefix}{counts[key]}", "code": obj.Name, "text": anchor.String, "note": note}, obj

    def read(self):
        return {"properties": read_prefs(self.properties),
                "fields": [field for field, _ in self.fields()]}

    def cursor(self):
        """Where a new field goes in the open window: the end of the selection,
        in the main text or a note."""
        controller = self.document.getCurrentController()
        if controller != self.controller:
            raise WriterError("selection")
        view = controller.getViewCursor()
        text, start, end = self.selection
        if not (text == self.body or text.supportsService(TEXT + "Footnote")
                or text.supportsService(TEXT + "Endnote")):
            raise WriterError("selection")
        if (view.getText() != text or text.compareRegionStarts(view.getStart(), start)
                or text.compareRegionStarts(view.getEnd(), end)):
            raise WriterError("selection")
        return text.createTextCursorByRange(end)

    def placeholder(self, name, bibliography, footnote, heading=None):
        if self.live:
            cursor = self.cursor()
        else:
            cursor = self.paragraph_cursor()
        with self.without_tracking():
            return self.place(cursor, name, bibliography, footnote, heading if self.live else None)

    def paragraph_cursor(self):
        paragraphs = []
        body = self.body.createEnumeration()
        while body.hasMoreElements():
            paragraph = body.nextElement()
            if not paragraph.supportsService(TEXT + "Paragraph"):
                continue
            section = paragraph.TextSection
            if section and section.Name.startswith(BIBLIOGRAPHY):
                continue
            # Empty lines are not counted, as a person counts paragraphs.
            if not paragraph.getString().strip():
                continue
            paragraphs.append(paragraph)
        if not paragraphs or (self.at is not None and self.at > len(paragraphs)):
            raise WriterError("paragraph")
        return self.body.createTextCursorByRange(paragraphs[self.at - 1 if self.at else -1].getEnd())

    def place(self, cursor, name, bibliography, footnote, heading=None):
        section = cursor.TextSection
        if not bibliography and section and section.Name.startswith(BIBLIOGRAPHY):
            # Rebuilding the bibliography would also erase the new citation.
            raise WriterError("selection")
        self.document.RecordChanges = False
        text = cursor.getText()
        name += " RND" + secrets.token_hex(5)
        if bibliography:
            cursor = self.under_heading(cursor, heading if text == self.body else None)
        elif footnote and text == self.body:
            note = self.document.createInstance(TEXT + "Footnote")
            text.insertTextContent(cursor, note, False)
            cursor = note.createTextCursor()
        else:
            # A citation is spaced from the word or citation before it.
            before = text.createTextCursorByRange(cursor)
            before.goLeft(1, True)
            if before.String and not before.String.isspace() and before.String not in "([{“‘":
                text.insertString(cursor, " ", False)
                cursor.collapseToEnd()
        self.attach(cursor, name, bibliography)
        return next(field["id"] for field, _ in self.fields() if field["code"] == name)

    def under_heading(self, cursor, heading):
        """A new paragraph for a bibliography after the cursor's paragraph, under
        `heading` in Heading 1, as Word's bibliography is. A heading with that
        text already at the cursor, or just above an empty line, is used as it is."""
        text = cursor.getText()
        paragraph = text.createTextCursorByRange(cursor)
        paragraph.gotoStartOfParagraph(False)
        paragraph.gotoEndOfParagraph(True)
        here = paragraph.String.strip()
        above = text.createTextCursorByRange(paragraph.getStart())
        above_text = ""
        if above.gotoPreviousParagraph(False):
            above.gotoEndOfParagraph(True)
            above_text = above.String.strip()
        named = heading and heading.strip().casefold()
        # Where the bibliography starts, so a failed command can take back what it added.
        self.placed_from = text.createTextCursorByRange(paragraph.getEnd())
        if not here and named and above_text.casefold() == named:
            # An empty line under the heading takes the bibliography itself.
            self.placed_from = None
            paragraph.collapseToStart()
            paragraph.ParaStyleName = "Standard"
            return paragraph
        cursor = text.createTextCursorByRange(paragraph.getEnd())
        if named and here.casefold() != named:
            if here:
                text.insertControlCharacter(cursor, PARAGRAPH_BREAK, False)
                cursor.collapseToEnd()
            cursor.ParaStyleName = "Heading 1"
            text.insertString(cursor, heading.strip(), False)
            cursor.collapseToEnd()
        elif not here and not named:
            cursor.ParaStyleName = "Standard"
            return cursor
        text.insertControlCharacter(cursor, PARAGRAPH_BREAK, False)
        cursor.collapseToEnd()
        cursor.ParaStyleName = "Standard"
        return cursor

    def remove(self, id):
        """Takes out a placeholder that is still empty, and the note made for it,
        or the heading and lines made for a bibliography."""
        for field, obj in self.fields():
            if field["id"] != id or field["text"]:
                continue
            text = obj.getAnchor().getText()
            with self.without_tracking():
                if obj.supportsService(TEXT + "TextSection"):
                    end = obj.getAnchor().getEnd()
                    obj.dispose()
                    start = getattr(self, "placed_from", None)
                    if start is not None:
                        added = text.createTextCursorByRange(start)
                        added.gotoRange(end, True)
                        added.setString("")
                    return
                obj.dispose()
                if text.supportsService(TEXT + "Footnote") and not text.getString():
                    text.getAnchor().setString("")
                    text.dispose()
            return

    # Puts the window's cursor just after a field, as typing continues there.
    def after(self, id):
        for field, obj in self.fields():
            if field["id"] == id:
                self.document.getCurrentController().getViewCursor().gotoRange(obj.getAnchor().getEnd(), False)
                return

    def apply(self, prefs, edits):
        """Writes each edit into a field that still has the code it was read
        with, then the preference pieces. Returns the ids it skipped."""
        with self.without_tracking():
            fields = {field["id"]: (field, obj) for field, obj in self.fields()}
            changed = []
            for edit in edits:
                field, obj = fields.get(edit["id"], (None, None))
                if field is None or field["code"] != edit["expect"]:
                    changed.append(edit["id"])
                    continue
                self.write(obj, edit)
            if prefs is not None:
                before = read_prefs(self.properties)
                set_prefs(self.properties, prefs)
                self.document.getUndoManager().addUndoAction(UndoPreferences(self.properties, before, prefs))
            return changed

    def attach(self, cursor, name, bibliography):
        obj = self.document.createInstance(TEXT + ("TextSection" if bibliography else "ReferenceMark"))
        obj.Name = name
        cursor.getText().insertTextContent(cursor, obj, True)

    def write(self, obj, edit):
        bibliography = obj.supportsService(TEXT + "TextSection")
        anchor = obj.getAnchor()
        text = anchor.getText()
        cursor = text.createTextCursorByRange(anchor)
        if edit.get("code_only"):
            if bibliography:
                obj.Name = edit["code"]
                return
            # A reference mark's name is fixed once attached. Delete its code
            # while retaining the existing text and character formatting.
            controller = self.document.getCurrentController()
            dispatch = self.context.ServiceManager.createInstanceWithContext(
                "com.sun.star.frame.DispatchHelper", self.context)
            dispatch.executeDispatch(controller.getFrame(), ".uno:DeleteFields", "", 0,
                                     (property_value("TypeName", "SetRef"), property_value("NamePrefix", obj.Name)))
        else:
            if bibliography or not cursor.String:
                obj.dispose()
            self.write_text(cursor, edit["paragraphs"])
            if bibliography:
                indent = edit.get("indent", {})
                cursor.ParaIsAutoFirstLineIndent = False
                # UNO uses hundredths of a millimetre; the engine uses points.
                cursor.ParaLeftMargin = round(indent.get("left_points", 0) * 2540 / 72)
                cursor.ParaFirstLineIndent = round(indent.get("first_line_points", 0) * 2540 / 72)
        self.attach(cursor, edit["code"], bibliography)

    def write_text(self, cursor, paragraphs):
        cursor.String = ""
        text = cursor.getText()
        span = text.createTextCursorByRange(cursor)
        start = None
        for index, runs in enumerate(paragraphs):
            if index:
                text.insertControlCharacter(span, PARAGRAPH_BREAK, True)
                if start is None:
                    start = span.getStart()
                span.collapseToEnd()
            for run in runs:
                if not run["text"]:
                    continue
                span.String = run["text"]
                if start is None:
                    start = span.getStart()
                span.CharPosture = uno.Enum("com.sun.star.awt.FontSlant", "ITALIC" if run["italic"] else "NONE")
                span.CharWeight = 150.0 if run["bold"] else 100.0
                span.CharCaseMap = 4 if run.get("small_caps") else 0
                span.CharUnderline = 1 if run.get("underline") else 0
                span.CharEscapement = {"superscript": 33, "subscript": -33}.get(run["script"], 0)
                span.CharEscapementHeight = 58 if span.CharEscapement else 100
                span.collapseToEnd()
        if start is not None:
            cursor.gotoRange(start, False)
            cursor.gotoRange(span, True)

    def save(self, prefs, edits):
        with self.without_tracking():
            fields = {field["id"]: (field, obj) for field, obj in self.fields()}
            for edit in edits:
                field, obj = fields[edit["id"]]
                if field["code"] != edit["expect"]:
                    raise WriterError("field-changed")
                self.write(obj, edit)
            if prefs is not None:
                set_prefs(self.properties, prefs)
        self.document.store()
