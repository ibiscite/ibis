# SPDX-License-Identifier: MIT
"""One Writer document's Zotero citations: reference marks named with their
codes, a ZOTERO_BIBL text section, and ZOTERO_PREF_ document properties.

A Word file holds them as Word fields instead, which Writer opens as field
marks. Writer loses a field mark's code when a deletion is undone, so an open
document keeps reference marks, and only the file being saved gets fields.

Both the headless runner (writer.py) and the Ibis add-on in Writer use this.
It only reads and changes the document; Ibis decides what to write."""

from contextlib import contextmanager, suppress
from functools import cmp_to_key
import secrets

import uno
import unohelper
from com.sun.star.beans import PropertyValue
from com.sun.star.beans.PropertyAttribute import READONLY, REMOVABLE
from com.sun.star.document import XUndoAction
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK


CITATION = "ZOTERO_ITEM CSL_CITATION "
BIBLIOGRAPHY = "ZOTERO_BIBL "
PREF = "ZOTERO_PREF_"
TEXT = "com.sun.star.text."
WORD = "ADDIN "
WORD_FIELD = "vnd.oasis.opendocument.field.UNHANDLED"
WORD_CODE = "vnd.oasis.opendocument.field.code"


# A catalogue key safe to show through either Writer adapter.
class WriterError(ValueError):
    pass


def property_value(name, value):
    prop = PropertyValue()
    prop.Name, prop.Value = name, value
    return prop


def entries(container):
    return (container.getByIndex(index) for index in range(container.getCount()))


def iterate(contents):
    listed = contents.createEnumeration()
    while listed.hasMoreElements():
        yield listed.nextElement()


def paragraphs(contents):
    """The paragraphs of a text or range, each with its portions."""
    for paragraph in iterate(contents):
        if paragraph.supportsService(TEXT + "Paragraph"):
            yield paragraph, iterate(paragraph)


def everything(document):
    """The portions of every paragraph, in notes, tables and frames too.
    Writer's own search passes over text it has not laid out yet."""
    def inside(contents):
        for content in iterate(contents):
            if content.supportsService(TEXT + "Paragraph"):
                yield from iterate(content)
            elif content.supportsService(TEXT + "TextTable"):
                for name in content.getCellNames():
                    yield from inside(content.getCellByName(name))

    yield from inside(document.getText())
    for contents in (document.getFootnotes(), document.getEndnotes(), document.getTextFrames()):
        for content in entries(contents):
            yield from inside(content)


def parameters(field):
    return field.Parameters


def fields_from_word(document):
    """Every Word field Writer opened, with its code."""
    for portion in everything(document):
        field = portion.Bookmark if portion.TextPortionType == "TextFieldStart" else None
        if field is not None and field.FieldType == WORD_FIELD:
            held = parameters(field)
            yield (held.getByName(WORD_CODE) if held.hasByName(WORD_CODE) else ""), field


def bare(code):
    """A code without the wrapper of a Word field."""
    code = code.strip()
    return code[len(WORD):].lstrip() if code.startswith(WORD) else code


def from_word(document, fields=None):
    """The citations and bibliographies still held as Word fields."""
    return [(code, field) for code, field in (fields_from_word(document) if fields is None else fields)
            if code.strip().startswith(WORD) and bare(code).startswith((CITATION, BIBLIOGRAPHY))]


def has_marks(document):
    return any(name.startswith(prefix) for prefix, contents in (
        (CITATION, document.getReferenceMarks()), (BIBLIOGRAPHY, document.getTextSections()),
    ) for name in contents.getElementNames())


def says_marks(document):
    """Whether the document has reference marks for citations, or its preferences
    say so. A Word file that says so without a field has lost its citations."""
    prefs = read_prefs(document.getDocumentProperties().getUserDefinedProperties())
    return has_marks(document) or "ReferenceMark" in "".join(value for _, value in prefs)


def set_code(field, code):
    field.FieldType = WORD_FIELD
    held = parameters(field)
    if held.hasByName(WORD_CODE):
        held.replaceByName(WORD_CODE, code)
    else:
        held.insertByName(WORD_CODE, code)


PARAGRAPH = ("Para",)
CHARACTER = ("Char", "HyperLinkURL", "HyperLinkTarget", "HyperLinkName")

class Comment:
    """A comment as it was, and the citations it starts and ends in, if any."""

    PROPERTIES = ("Author", "Initials", "Content", "DateTimeValue", "Resolved", "ParaId", "ParaIdParent")

    def __init__(self, field):
        anchor = field.getAnchor()
        self.field = field
        self.name, self.parent = field.Name, field.ParentName
        self.ranged = bool(anchor.String)
        self.before = anchor.getText().createTextCursorByRange(anchor.getStart())
        self.properties = {name: field.getPropertyValue(name) for name in self.PROPERTIES}
        self.start = self.end = None


settable = {}  # The formatting properties of each kind of object, which are many and never change.


def direct(portion, prefixes):
    """The formatting given to a portion itself, by property name."""
    kind = portion.getImplementationName(), prefixes
    if kind not in settable:
        settable[kind] = tuple(
            prop.Name for prop in portion.getPropertySetInfo().getProperties()
            if prop.Name.startswith(prefixes) and "AutoStyle" not in prop.Name and not prop.Attributes & READONLY)
    names = settable[kind]
    return {name: portion.getPropertyValue(name)
            for name, state in zip(names, portion.getPropertyStates(names)) if state.value == "DIRECT_VALUE"}


def format_as(cursor, prefixes, wanted):
    for name in direct(cursor, prefixes):
        if name not in wanted:
            cursor.setPropertyToDefault(name)
    # A style replaces the formatting given before it.
    for name, value in sorted(wanted.items(), key=lambda pair: "StyleName" not in pair[0]):
        with suppress(Exception):  # One property Writer refuses must not cost the citation.
            cursor.setPropertyValue(name, value)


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


class UndoCodes(unohelper.Base, XUndoAction):
    # Undo brings a field from Word back without its code. Added before the
    # fields go, this runs once they are all back.

    Title = ""

    def __init__(self, document, codes):
        self.document = document
        self.codes = codes

    def undo(self):
        for code, (now, field) in zip(self.codes, fields_from_word(self.document)):
            if code and not now:
                set_code(field, code)

    def redo(self):
        pass


class Writer:
    """`at` names a body paragraph for the headless runner; `live` puts new
    fields at the cursor in the document's window instead."""

    def __init__(self, document, at=None, live=False, context=None):
        self.document = document
        self.context = context or uno.getComponentContext()
        self.body = document.getText()
        self.at = at
        self.live = live
        # What `lend` holds as Word fields, and the name of its Undo step.
        self.lent = []
        self.lending = ""
        self.word = None  # The Word fields, which only `apply` changes.
        self.properties = document.getDocumentProperties().getUserDefinedProperties()
        self.snapshot = None
        if live:
            self.controller = document.getCurrentController()
            view = self.controller.getViewCursor()
            self.selection = (view.getText(), view.getStart(), view.getEnd())

    @contextmanager
    def still(self):
        """The window waits for the last step. Writer would lay out every footnote
        again after each change, and after an Undo at each text it is asked for."""
        self.document.lockControllers()
        try:
            yield
        finally:
            self.document.unlockControllers()

    @contextmanager
    def changing(self):
        """Ibis's own changes are not tracked."""
        record_changes = self.document.RecordChanges
        with self.still():
            try:
                self.document.RecordChanges = False
                yield
            finally:
                self.document.RecordChanges = record_changes

    def fields(self):
        with self.still():
            return list(self.each_field())

    def each_field(self):
        notes = {}
        for prefix, collection in (("n", self.document.getFootnotes()), ("e", self.document.getEndnotes())):
            for index, note in enumerate(entries(collection), 1):
                notes[prefix, note.ReferenceId] = (index, note.getAnchor())

        if self.word is None:
            self.word = list(fields_from_word(self.document))
        held = from_word(self.document, self.word)
        for prefix, contents in ((CITATION, self.document.getReferenceMarks()),
                                 (BIBLIOGRAPHY, self.document.getTextSections())):
            # After Undo Writer can list the same mark name twice.
            held += [(code, contents.getByName(code)) for code in dict.fromkeys(contents.getElementNames())
                     if code.startswith(prefix)]
        located = []
        for code, obj in held:
            anchor = obj.getAnchor()
            text = anchor.getText()
            story, note, position = "b", 0, anchor
            if text.supportsService(TEXT + "Endnote"):
                story = "e"
            elif text.supportsService(TEXT + "Footnote"):
                story = "n"
            if story != "b":
                note, position = notes[story, text.ReferenceId]
            located.append((story, note, position, anchor, obj, code))

        def compare(left, right):
            order = self.body.compareRegionStarts(right[2], left[2])
            if order == 0 and left[:2] == right[:2]:
                order = left[3].getText().compareRegionStarts(right[3], left[3])
            return order

        counts = {}
        for story, note, _, anchor, obj, code in sorted(located, key=cmp_to_key(compare)):
            key = (story, note)
            counts[key] = counts.get(key, 0) + 1
            prefix = f"{story}{note}." if note else story
            yield {"id": f"{prefix}{counts[key]}", "code": code, "text": anchor.String, "note": note}, obj

    def read(self):
        self.snapshot = {"properties": read_prefs(self.properties),
                         "fields": [field for field, _ in self.fields()]}
        return self.snapshot

    def check(self):
        if self.snapshot != self.read():
            raise WriterError("field-changed")
        if self.document.isReadonly():
            raise WriterError("read-only")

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

    def selected(self):
        cursor = self.cursor()
        text = cursor.getText()
        for field, obj in self.fields():
            anchor = obj.getAnchor()
            if (field["code"].startswith(CITATION) and text == anchor.getText()
                    and text.compareRegionStarts(anchor, cursor) >= 0
                    and text.compareRegionEnds(anchor, cursor) <= 0):
                return field
        raise WriterError("selection")

    def insertion(self):
        self.check()
        return self.cursor() if self.live else self.paragraph_cursor()

    def preceding(self):
        """The character before a new citation. Ibis says what goes between them."""
        cursor = self.insertion()
        before = cursor.getText().createTextCursorByRange(cursor)
        before.goLeft(1, True)
        return before.String

    def placeholder(self, name, bibliography, footnote, heading=None, space=""):
        cursor = self.insertion()
        with self.changing():
            return self.place(cursor, name, bibliography, footnote, heading, space)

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

    def place(self, cursor, name, bibliography, footnote, heading=None, space=""):
        section = cursor.TextSection
        if not bibliography and section and section.Name.startswith(BIBLIOGRAPHY):
            # Rebuilding the bibliography would also erase the new citation.
            raise WriterError("selection")
        text = cursor.getText()
        name += " RND" + secrets.token_hex(5)
        if bibliography:
            # A note's position in the manuscript is its body reference.
            if text != self.body:
                cursor = self.body.createTextCursorByRange(text.getAnchor().getEnd())
            cursor = self.under_heading(cursor, heading)
        elif footnote and text == self.body:
            note = self.document.createInstance(TEXT + "Footnote")
            text.insertTextContent(cursor, note, False)
            cursor = note.createTextCursor()
        elif space:
            text.insertString(cursor, space, False)
            cursor.collapseToEnd()
        self.placeholder_name = name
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

    def places(self, notes, ids):
        """What stands around the citations a restyle would move, in document
        order: each in the text, or those of one note together."""
        self.check()
        groups = {}
        for field, obj in self.fields():
            if field["id"] in ids:
                groups.setdefault(field["id"] if notes else field["id"].split(".")[0], []).append((field["id"], obj))
        noted = [note.getAnchor() for note in entries(self.document.getFootnotes())]
        places, earlier = [], 0
        for group in groups.values():
            ids, marks = zip(*group)
            at, outside = self.around(notes, marks)
            # Both come in document order, so a long paper is walked once.
            while earlier < len(noted) and self.body.compareRegionStarts(noted[earlier], at) > 0:
                earlier += 1
            places.append({"ids": list(ids), "before": self.before(at), "notes_before": earlier, "outside": outside})
        return places

    def around(self, notes, marks):
        """Where the citations stand in the text, and what else their note holds."""
        anchors = [mark.getAnchor() for mark in marks]
        outside = None
        at = anchors[0]
        if not notes:
            note, outside = at.getText(), ""
            rest = note.createTextCursor()
            rest.gotoStart(False)
            for anchor in anchors:
                rest.gotoRange(anchor.getStart(), True)
                outside += rest.String
                rest.gotoRange(anchor.getEnd(), False)
            rest.gotoEnd(True)
            outside += rest.String
            names = [mark.Name for mark in marks]
            if not all(self.only_text(paragraph, names) for paragraph in iterate(note)):
                outside = None
            at = note.getAnchor()
        return at, outside

    # Whether it holds nothing but text and the reference marks named.
    @staticmethod
    def only_text(paragraph, marks):
        return paragraph.supportsService(TEXT + "Paragraph") and all(
            portion.TextPortionType == "Text"
            or portion.TextPortionType == "ReferenceMark" and portion.ReferenceMark.Name in marks
            for portion in iterate(paragraph))

    @staticmethod
    def before(place):
        """The two characters before a place, a note's anchor as U+0002."""
        text = place.getText()
        cursor = text.createTextCursorByRange(place.getStart())
        found = ""
        while len(found) < 2 and not cursor.isStartOfParagraph() and cursor.goLeft(1, True):
            found = ("\x02" if cursor.Footnote or cursor.Endnote else cursor.String[:1] or "\ufffc") + found
            cursor.collapseToStart()
        return found

    # Carries out the engine's steps. A moved mark keeps its code and text.
    def convert(self, steps):
        self.check()
        fields = {field["id"]: (field, obj) for field, obj in self.fields()}
        # Citations go into notes first to last: a note put right after one
        # still in the text would become part of its mark.
        if steps[0]["step"] == "to-note":
            steps = reversed(steps)
        with self.changing():
            for step in steps:
                if step["step"] == "to-note":
                    self.to_note(*fields[step["id"]], step["remove"])
                else:
                    self.to_text([(*fields[one["id"]], one["before"]) for one in step["citations"]])

    def to_note(self, field, obj, remove):
        anchor = obj.getAnchor()
        text = anchor.getText()
        gap = text.createTextCursorByRange(anchor.getStart())
        if remove and gap.goLeft(len(remove), True) and gap.String == remove:
            gap.gotoRange(anchor.getEnd(), True)
        else:
            gap = anchor
        note = self.document.createInstance(TEXT + "Footnote")
        text.insertTextContent(gap, note, True)
        cursor = note.createTextCursor()
        cursor.String = field["text"]
        self.attach(cursor, field["code"], False)

    def to_text(self, citations):
        note = citations[0][1].getAnchor().getText()
        place = note.getAnchor()
        text = place.getText()
        cursor = text.createTextCursorByRange(place.getStart())
        # The old marks go first: two marks cannot share a name.
        note.dispose()
        for field, _, before in citations:
            text.insertString(cursor, before, False)
            cursor.collapseToEnd()
            cursor.String = field["text"]
            self.attach(cursor, field["code"], False)
            cursor.collapseToEnd()

    def remove(self, id):
        """Takes out a placeholder that is still empty, and the note made for it,
        or the heading and lines made for a bibliography."""
        for field, obj in self.fields():
            if field["id"] != id or field["text"] or field["code"] != self.placeholder_name:
                continue
            text = obj.getAnchor().getText()
            with self.changing():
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
        self.check()
        with self.changing():
            fields = {field["id"]: (field, obj) for field, obj in self.fields()}
            for edit in edits:
                if edit["id"] not in fields or fields[edit["id"]][0]["code"] != edit["expect"]:
                    raise WriterError("field-changed")
            leaving = [(edit["code"], fields[edit["id"]][1]) for edit in edits if edit["code"].strip().startswith(WORD)]
            if leaving:
                self.lend(leaving)
            else:
                codes = [code for code, _ in self.word]
                if any(codes):
                    self.document.getUndoManager().addUndoAction(UndoCodes(self.document, codes))
                for edit in edits:
                    self.write(fields[edit["id"]][1], edit)
            self.word = None
            if prefs is not None:
                before = read_prefs(self.properties)
                # Undo knows the old ones before the first of them goes.
                self.document.getUndoManager().addUndoAction(UndoPreferences(self.properties, before, prefs))
                set_prefs(self.properties, prefs)
            return []

    @contextmanager
    def without_undo(self):
        manager = self.document.getUndoManager()
        manager.lock()
        try:
            yield
        finally:
            manager.unlock()

    @staticmethod
    def tracked(changes, anchor):
        """The tracked insertion or deletion the whole range is part of."""
        text = anchor.getText()
        for change in changes:
            start, end = change.RedlineStart, change.RedlineEnd
            if (start.getText() == text and end.getText() == text and text.compareRegionStarts(start, anchor) >= 0
                    and text.compareRegionEnds(anchor, end) >= 0):
                return change.RedlineType, tuple(property_value(name, change.getPropertyValue(name))
                                                 for name in ("RedlineAuthor", "RedlineDateTime"))
        return None

    @staticmethod
    def up_to(obj, following):
        """The range of a citation. Writer can let its mark grow over the
        citation right after it, whose text is not this one's."""
        anchor = obj.getAnchor()
        text = anchor.getText()
        if following is None or following.getAnchor().getText() != text:
            return anchor
        start = following.getAnchor().getStart()
        if text.compareRegionStarts(anchor, start) <= 0 or text.compareRegionStarts(start, anchor.getEnd()) <= 0:
            return anchor
        held = text.createTextCursorByRange(anchor.getStart())
        held.gotoRange(start, True)
        return held

    @staticmethod
    def touch(comments, portion, anchor, index):
        """Notes which comment starts or ends at a portion of citation `index`."""
        if portion.TextPortionType not in ("Annotation", "AnnotationEnd"):
            return
        text = portion.getText()
        for comment in comments:
            span = comment.field.getAnchor()
            if span.getText() != text:
                continue
            if (comment.start is None and text.compareRegionStarts(anchor, span) >= 0
                    and text.compareRegionStarts(span, anchor.getEnd()) > 0):
                comment.start = index
            if comment.end is None and text.compareRegionStarts(span.getEnd(), portion.getEnd()) == 0:
                comment.end = index

    def keep_comments(self, comments):
        """Makes the comments on citations anew, around the Word fields as Word
        has them: Writer opens a comment inside a field without its text."""
        renamed = {}
        for held in comments:
            if held.start is None and held.end is None:
                continue
            text = held.before.getText()
            if held.end is None:
                end = text.createTextCursorByRange(held.field.getAnchor().getEnd())
                held.field.dispose()
            else:
                end = text.createTextCursorByRange(self.lent[held.end].getAnchor().getEnd())
            if held.ranged:
                end.gotoRange(held.before if held.start is None else self.lent[held.start].getAnchor().getStart(), True)
            comment = self.document.createInstance(TEXT + "textfield.Annotation")
            for name, value in held.properties.items():
                comment.setPropertyValue(name, value)
            text.insertTextContent(end, comment, held.ranged)
            renamed[held.name] = comment.Name
            if held.parent:  # A reply knows its comment by name.
                comment.ParentName = renamed.get(held.parent, held.parent)

    def lend(self, leaving):
        """Holds the citations as Word fields for the moment a file is saved.
        Writer cannot undo a field an extension adds, so the empty fields go
        in and out unrecorded, and one Undo in between returns the rest."""
        ready = []
        changes = [change for change in iterate(self.document.getRedlines())
                   if change.RedlineType in ("Insert", "Delete")]
        comments = [Comment(field) for field in iterate(self.document.getTextFields())
                    if field.supportsService(TEXT + "textfield.Annotation")]
        for index, ((code, obj), following) in enumerate(zip(leaving, [*leaving[1:], (None, None)])):
            anchor = self.up_to(obj, following[1])
            whole = self.tracked(changes, anchor)
            copied = []
            for paragraph, portions in paragraphs(anchor.getText().createTextCursorByRange(anchor)):
                copied.append((direct(paragraph, PARAGRAPH), []))
                for portion in portions:
                    self.touch(comments, portion, anchor, index)
                    if portion.String:
                        copied[-1][1].append((portion.String, direct(portion, CHARACTER),
                                              None if whole else self.tracked(changes, portion)))
            ready.append((code, obj, whole, copied))
        with self.without_undo():
            for code, obj, *_ in ready:
                anchor = obj.getAnchor()
                field = self.document.createInstance(TEXT + "Fieldmark")
                anchor.getText().insertTextContent(anchor.getStart(), field, False)
                set_code(field, code)
                self.lent.append(field)
        for (_, obj, whole, copied), field, following in zip(ready, self.lent, [*self.lent[1:], None]):
            text = field.getAnchor().getText()
            cursor = text.createTextCursorByRange(field.getAnchor().getEnd())
            cursor.goLeft(1, False)
            for index, (_, runs) in enumerate(copied):
                if index:
                    text.insertControlCharacter(cursor, PARAGRAPH_BREAK, False)
                    cursor.collapseToEnd()
                for string, formatting, change in runs:
                    text.insertString(cursor, string, True)
                    format_as(cursor, CHARACTER, formatting)
                    if change:
                        cursor.makeRedline(*change)
                    cursor.collapseToEnd()
            original = text.createTextCursorByRange(field.getAnchor().getEnd())
            original.gotoRange(self.up_to(obj, following).getEnd(), True)
            section = obj.supportsService(TEXT + "TextSection")
            if section:
                self.unwrap(obj)
            original.String = ""
            if section:
                for (formatting, _), (paragraph, _) in zip(
                        copied, paragraphs(text.createTextCursorByRange(field.getAnchor()))):
                    format_as(paragraph, PARAGRAPH, formatting)
            if whole:
                text.createTextCursorByRange(field.getAnchor()).makeRedline(*whole)
        self.keep_comments(comments)

    def give_back(self):
        """Everything as it was before `lend`, once the file is written."""
        manager = self.document.getUndoManager()
        if manager.isUndoPossible() and manager.getCurrentUndoActionTitle() == self.lending:
            manager.undo()
            manager.clearRedo()
        with self.without_undo():
            for field in self.lent:
                field.dispose()
        self.lent = []

    @staticmethod
    def unwrap(obj):
        """The text of a field, with the field around it gone. The text must still
        be there: Writer crashes at any change to a section that ran over several
        pages and was emptied first."""
        anchor = obj.getAnchor()
        cursor = anchor.getText().createTextCursorByRange(anchor)
        obj.dispose()
        return cursor

    def attach(self, cursor, name, bibliography):
        obj = self.document.createInstance(TEXT + ("TextSection" if bibliography else "ReferenceMark"))
        obj.Name = name
        cursor.getText().insertTextContent(cursor, obj, True)

    def write(self, obj, edit):
        bibliography = edit["code"].startswith(BIBLIOGRAPHY)
        word = obj.supportsService(TEXT + "Fieldmark")
        anchor = obj.getAnchor()
        if word or not edit.get("code_only") and (bibliography or not anchor.String):
            cursor = self.unwrap(obj)
        else:
            cursor = anchor.getText().createTextCursorByRange(anchor)
        if edit.get("code_only") and word:
            pass
        elif edit.get("code_only"):
            if bibliography:
                obj.Name = edit["code"]
                return
            # A reference mark's name is fixed once attached. Delete its code
            # while retaining the existing text and character formatting.
            controller = self.document.getCurrentController()
            dispatch = self.context.ServiceManager.createInstanceWithContext(
                "com.sun.star.frame.DispatchHelper", self.context)
            marks = self.document.getReferenceMarks()
            old = obj.Name
            if any(name != old and name.startswith(old) for name in marks.getElementNames()):
                raise WriterError("field-changed")
            dispatch.executeDispatch(controller.getFrame(), ".uno:DeleteFields", "", 0,
                                     (property_value("TypeName", "SetRef"), property_value("NamePrefix", old)))
            if marks.hasByName(old):
                raise WriterError("field-changed")
        else:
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
        self.apply(prefs, edits)
        self.document.store()
