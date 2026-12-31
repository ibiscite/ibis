# SPDX-License-Identifier: MIT
"""One Writer document's Zotero citations: reference marks named with their
codes, a ZOTERO_BIBL text section, and ZOTERO_PREF_ document properties.

A Word file holds them as Word fields instead, which Writer opens as field
marks. Writer loses a field mark's code when a deletion is undone, so an open
document keeps reference marks, and only the file being saved gets fields.

Both the headless runner (writer.py) and the Ibis add-on in Writer use this.
It only reads and changes the document; Ibis decides what to write."""

from contextlib import contextmanager, suppress
from difflib import SequenceMatcher
from functools import cmp_to_key
import json
import re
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
    return each(contents.createEnumeration())


def each(listed):
    while listed.hasMoreElements():
        yield listed.nextElement()


def paragraphs(contents):
    """The paragraphs of a text or range, each with its portions."""
    for paragraph in iterate(contents):
        if paragraph.supportsService(TEXT + "Paragraph"):
            yield paragraph, iterate(paragraph)


def margins(document):
    """The texts of the headers and footers."""
    for style in entries(document.getStyleFamilies().getByName("PageStyles")):
        for margin in ("Header", "Footer"):
            if style.getPropertyValue(margin + "IsOn"):
                yield style.getPropertyValue(margin + "Text")
                for pages, shared in (("Left", "IsShared"), ("First", None)):
                    if not style.getPropertyValue(margin + shared if shared else "FirstIsShared"):
                        yield style.getPropertyValue(margin + "Text" + pages)


def boxes(shapes):
    """The texts of the shapes that hold one, as every frame of a Word file does."""
    for shape in entries(shapes):
        if shape.supportsService("com.sun.star.drawing.GroupShape"):
            yield from boxes(shape)
        elif getattr(shape, "TextBox", False):
            yield shape.TextBoxContent


def inside(contents):
    """The paragraphs of a text, those in its tables too."""
    for content in iterate(contents):
        if content.supportsService(TEXT + "Paragraph"):
            yield content
        elif content.supportsService(TEXT + "TextTable"):
            for name in content.getCellNames():
                yield from inside(content.getCellByName(name))


def every_paragraph(document):
    """Every paragraph, in notes, tables, frames, headers and footers too.
    Writer's own search passes over text it has not laid out yet."""
    yield from inside(document.getText())
    for contents in (document.getFootnotes(), document.getEndnotes(), document.getTextFrames()):
        for content in entries(contents):
            yield from inside(content)
    for box in boxes(document.getDrawPage()):
        yield from inside(box)
    for margin in margins(document):
        yield from inside(margin)


def everything(document):
    """The portions of every paragraph."""
    for paragraph in every_paragraph(document):
        yield from iterate(paragraph)


def parameters(field):
    return field.Parameters


def word_field(portion):
    """The Word field that starts at a portion, with its code, if one does."""
    field = portion.Bookmark if portion.TextPortionType == "TextFieldStart" else None
    if field is None or field.FieldType != WORD_FIELD:
        return None
    held = parameters(field)
    return (held.getByName(WORD_CODE) if held.hasByName(WORD_CODE) else ""), field


def fields_from_word(document):
    """Every Word field Writer opened, with its code."""
    return [found for portion in everything(document) if (found := word_field(portion))]


def hidden_section(section):
    while section:
        if not section.IsVisible:
            return True
        section = section.ParentSection
    return False


def pictured(portion):
    if portion.TextPortionType not in ("Frame", "TextContent"):
        return False
    contents = portion.createContentEnumeration(TEXT + "TextContent")
    return any(content.supportsService(TEXT + "TextGraphicObject") for content in each(contents))


class Survey:
    """One walk over the document: its Word fields, and what stands on its
    citations and bibliographies that new text would take away."""

    # What a citation's or bibliography's own text is made of, and what Ibis puts back.
    KNOWN = ("Text", "Redline", "ReferenceMark", "Annotation", "AnnotationEnd", "SoftPageBreak")

    def __init__(self, document, texts=()):
        """`texts` are looked for where they are only text."""
        self.word = []
        self.copied = set()
        self.concealed = False
        # The marks a tracked insertion or deletion holds whole.
        self.tracked = set()
        self.deleted = set()
        self.bold = {}
        # The marks and bibliographies with a note, a picture or a field in them,
        # and with those the ones where only a part is a tracked change.
        self.more = set()
        # And what the person has to settle there: a revision, a link, a note, a picture,
        # or None for anything else.
        self.held = {}
        reasons = {}
        # The marks that go on over a note or picture, and how much text is before it.
        self.grown = {}
        # The marks and bibliographies a comment starts or ends in.
        self.commented = set()
        changes, inside, sizes, in_field = {}, {}, {}, 0

        def grow(reason=None):
            for name in inside:
                self.grown.setdefault(name, sizes[name])
                reasons.setdefault(name, reason)

        for paragraph in every_paragraph(document):
            for name in inside:
                sizes[name] += 1
            section = paragraph.TextSection
            listed = section.Name if section and section.Name.startswith(BIBLIOGRAPHY) else None
            # The paragraph's own text, with a gap for what is more than that.
            words = ""
            # The comment that starts, or the mark that ends, right here.
            comment = ended = None
            for portion in iterate(paragraph):
                kind = portion.TextPortionType
                if kind not in self.KNOWN and not (kind == "Bookmark" and portion.Bookmark.Name.startswith("_")):
                    reason = "note" if kind == "Footnote" else "picture" if pictured(portion) else None
                    grow(reason)
                    if listed:
                        self.more.add(listed)
                        reasons.setdefault(listed, reason)
                elif kind == "Text" and portion.String:
                    self.more.update(self.grown.keys() & inside)
                if portion.String or kind == "TextFieldStart":
                    comment = ended = None
                if kind == "TextFieldStart":
                    in_field += 1
                    if found := word_field(portion):
                        self.word.append(found)
                elif kind == "TextFieldEnd":
                    in_field = max(0, in_field - 1)
                elif kind == "Redline":
                    if portion.RedlineType not in ("Insert", "Delete"):
                        continue
                    if portion.IsStart:
                        changes[portion.RedlineIdentifier] = portion.RedlineType
                    else:
                        changes.pop(portion.RedlineIdentifier, None)
                elif kind == "ReferenceMark":
                    name = portion.ReferenceMark.Name
                    if not name.startswith(CITATION):
                        grow()
                    elif portion.IsStart:
                        inside[name], sizes[name] = set(), 0
                        if comment:
                            self.commented.add(name)
                    elif (parts := inside.pop(name, None)) is not None:
                        ended = name
                        if len(parts) > 1:
                            self.held.setdefault(name, "revision")
                        elif any(parts):
                            self.tracked.add(name)
                elif kind in ("Annotation", "AnnotationEnd"):
                    self.commented.update(inside)
                    if kind == "Annotation":
                        comment = True
                    elif ended:
                        self.commented.add(ended)
                    if listed:
                        self.commented.add(listed)
                elif text := portion.String:
                    # Save cannot number a citation that a reader may never see.
                    if inside and ("Delete" in changes.values() or portion.CharHidden or hidden_section(section)):
                        self.concealed = True
                    for name, parts in inside.items():
                        if "Delete" in changes.values():
                            self.deleted.add(name)
                        if kind == "Text" and portion.HyperLinkURL:
                            self.held.setdefault(name, "link")
                        elif kind == "Text" and portion.CharWeight and portion.CharWeight > 100:
                            self.bold.setdefault(name, []).append((sizes[name], text, portion.CharWeight))
                        parts.add(frozenset(changes))
                        sizes[name] += length(text)
                    if listed and changes:
                        self.held.setdefault(listed, "revision")
                    if listed and kind == "Text" and portion.HyperLinkURL:
                        self.held.setdefault(listed, "link")
                    own_text = kind == "Text" and not (inside or in_field or "Delete" in changes.values())
                    words += text if own_text else "\0"
            # A bibliography or a table of contents is written anew by itself.
            if not listed and not paragraph.DocumentIndex:
                self.copied.update(known for known in texts if known in words)
        for name in self.more:
            self.held.setdefault(name, reasons.get(name))


# Formatting that says something. The font and the language of a citation do not.
SPECIAL = {"CharWeight": 100, "CharUnderline": 0, "CharStrikeout": 0, "CharCaseMap": 0, "CharEscapement": 0,
           "CharRelief": 0, "CharContoured": False, "CharShadowed": False, "CharHidden": False,
           "CharStyleName": "", "CharStyleNames": (), "HyperLinkURL": ""}


class Typed:
    """The main text as it reads, a string for each paragraph, and what stands
    where in it. A note, picture or field counts as one sign or as its text."""

    def __init__(self, document):
        self.paragraphs = []
        # The marks, tracked changes and fields that go on into the next paragraph.
        inside_of, changes, in_fields = {}, {}, []
        for paragraph in inside(document.getText()):
            section = paragraph.TextSection
            held = {"live": bool(section and section.Name.startswith(BIBLIOGRAPHY)), "protected": self.locked(paragraph)}
            # Each piece of text, with where it starts, what it is and the marks it is in.
            pieces, points, size, commented = [], [], 0, False
            # An index is written anew by itself, and nobody sees what is hidden.
            passed = bool(paragraph.DocumentIndex) or hidden_section(section)
            revised = bool(changes)
            for portion in iterate(paragraph):
                kind = portion.TextPortionType
                if kind == "Redline":
                    revised = True
                    if portion.IsStart:
                        changes[portion.RedlineIdentifier] = portion.RedlineType
                    else:
                        changes.pop(portion.RedlineIdentifier, None)
                elif kind in ("ReferenceMark", "Bookmark"):
                    name = getattr(portion, kind).Name
                    if name == "_GoBack":
                        continue
                    if not name.startswith(CITATION):
                        points.append(size)
                    if not portion.IsCollapsed:
                        if portion.IsStart:
                            inside_of[kind, name] = True
                        else:
                            inside_of.pop((kind, name), None)
                elif kind == "TextFieldStart":
                    found = word_field(portion)
                    in_fields.append("LiveField" if found and from_word(document, [found]) else "Field")
                elif kind == "TextFieldEnd":
                    del in_fields[-1:]
                elif kind in ("Annotation", "AnnotationEnd"):
                    commented = True
                elif kind not in ("SoftPageBreak", "TextFieldSeparator") and not passed:
                    text = portion.String or ("" if kind == "Text" else "\ufffc")
                    # Deleted and hidden words are no evidence of what the text says.
                    if text and not portion.CharHidden and "Delete" not in changes.values():
                        kind = kind if not in_fields else max(in_fields)
                        pieces.append((size, text, kind, portion, frozenset(name for _, name in inside_of)))
                        size += len(text)
            self.paragraphs.append({**held, "revised": revised, "pieces": pieces, "points": points,
                                    "commented": commented,
                                    "text": "".join(text for _, text, *_ in pieces)})
        self.comments = [(anchor := field.getAnchor(), "\n" in anchor.String)
                         for field in iterate(document.getTextFields())
                         if field.supportsService(TEXT + "textfield.Annotation")]

    @staticmethod
    def locked(paragraph):
        cell, section = paragraph.Cell, paragraph.TextSection
        while section:
            if section.IsProtected:
                return True
            section = section.ParentSection
        return bool(cell and cell.IsProtected)

    def find(self, paragraph, cite, nth):
        """What keeps the citation from being replaced, if anything, else its range and pieces."""
        held = self.paragraphs[paragraph]
        start = -len(cite)
        for _ in range(nth + 1):
            start = held["text"].find(cite, start + len(cite))
            if start < 0:
                raise WriterError("typed-changed")
        end = start + len(cite)
        pieces = [piece for piece in held["pieces"] if piece[0] < end and piece[0] + len(piece[1]) > start]
        names = set().union(*(piece[4] for piece in pieces))
        if held["live"] or any(name.startswith(CITATION) for name in names) or any(
                kind == "LiveField" for _, _, kind, *_ in pieces):
            return "live", None, pieces, start
        if held["protected"]:
            return "protected", None, pieces, start
        if held["revised"]:
            return "revised", None, pieces, start
        if any(kind != "Text" for _, _, kind, *_ in pieces):
            return "formatted", None, pieces, start
        (first, _, _, opens, _), (last, _, _, closes, _) = pieces[0], pieces[-1]
        text = opens.getText()
        place = part(text, opens.getStart(), length(held["text"][first:start]), 0)
        place.gotoRange(part(text, closes.getStart(), length(held["text"][last:end]), 0), True)
        if place.String != cite:
            return "formatted", None, pieces, start
        if names or any(start <= at <= end for at in held["points"]) or any(
                (held["commented"] or long) and comment.getText() == text and text.compareRegionStarts(place, comment.getEnd()) >= 0
                and text.compareRegionStarts(comment, place.getEnd()) >= 0 for comment, long in self.comments):
            return "annotated", None, pieces, start
        return "text", place, pieces, start

    def looks(self, paragraph, pieces, start, size):
        """Which characters of a citation are italic, and whether it looks like the
        text next to it. None when it has formatting a citation can't say."""
        formats, italic = [], []
        for at, text, _, portion, _ in pieces:
            given = self.look(portion)
            if any(name in given and given[name] != value for name, value in SPECIAL.items()):
                return None
            posture = given.pop("CharPosture", None)
            slanted = posture is not None and posture.value == "ITALIC"
            italic += [slanted] * (min(at + len(text), start + size) - max(at, start))
            formats.append(given)
        everything = self.paragraphs[paragraph]["pieces"]
        # New text looks like the character before it, or at the start like the one after.
        before = [piece for piece in everything if piece[0] < start]
        after = [piece for piece in everything if piece[0] + len(piece[1]) > start + size]
        beside = before[-1:] or after[:1]
        plain = not any(italic) and all(given == formats[0] for given in formats)
        for _, _, kind, portion, _ in beside:
            given = self.look(portion) if kind == "Text" else {}
            given.pop("CharPosture", None)
            plain = plain and given == formats[0]
        return italic, plain

    @staticmethod
    def look(portion):
        """The formatting a reader can see. Word files also keep who typed what when."""
        return {name: value for name, value in direct(portion, CHARACTER).items()
                if "Rsid" not in name and "InteropGrabBag" not in name}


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


def length(text):
    """A text's length as Writer counts it."""
    return len(text.encode("utf-16-le")) // 2


def part(text, start, skip, size):
    """`size` characters of a text, `skip` after `start`."""
    cursor = text.createTextCursorByRange(start)
    # Writer moves a cursor by at most 32,767 at once.
    for count, select in ((skip, False), (size, True)):
        while count > 0 and cursor.goRight(min(count, 30000), select):
            count -= 30000
    return cursor


def restore_weight(cursor, original, bold):
    """Keep the weight on unchanged words, never on a replacement name."""
    # A character diff could turn bold Vale into partly bold Hale.
    before, after = (re.findall(r"\w+|\W", text) for text in (original, cursor.String))
    for old, new, count in SequenceMatcher(None, before, after).get_matching_blocks():
        start = length("".join(before[:old]))
        end = start + length("".join(before[old:old + count]))
        shift = length("".join(after[:new])) - start
        for offset, text, weight in bold:
            low, high = max(start, offset), min(end, offset + length(text))
            if low < high:
                span = part(cursor.getText(), cursor.getStart(), low + shift, high - low)
                span.CharWeight = weight


def renamed(name):
    """A mark's name for one more mark: two cannot share a name."""
    return re.sub(r" RND\w*$", "", name) + " RND" + secrets.token_hex(5)


def printed(code):
    """The text Ibis or Zotero gave a citation, as its code keeps it."""
    with suppress(ValueError, LookupError, TypeError, AttributeError):
        stored = json.JSONDecoder().raw_decode(code, code.index("{"))[0]["properties"]["plainCitation"]
        return stored if isinstance(stored, str) else ""
    return ""


def own(code, text):
    """Where a citation's own text ends in its mark's, when there is more.
    Writer lets a mark that was moved grow over what is typed or cited right
    after it, which is not part of the citation."""
    stored = printed(code) if code.startswith(CITATION) else ""
    if not stored or text == stored or not text.startswith(stored):
        return None
    # A number or name with more signs in it was changed by hand.
    return None if stored[-1].isalnum() and text[len(stored)].isalnum() else len(stored)


# The text of each citation seen in a document since it was opened, by
# the document's id. Writer pastes a copied citation as text only.
seen = {}


NUMBERED = re.compile(r"\[\d.*\]")


def remember(document):
    """The citations seen so far, whose text is enough to know a copy by."""
    known = seen.setdefault(document.RuntimeUID, set())
    for name in document.getReferenceMarks().getElementNames():
        text = printed(name) if name.startswith(CITATION) else ""
        # A bare or raised number may be anything; one in square brackets is a citation.
        if len(text) >= 5 and any(sign.isalpha() for sign in text) or NUMBERED.fullmatch(text):
            known.add(text)
    return known


PARAGRAPH = ("Para",)
CHARACTER = ("Char", "HyperLinkURL", "HyperLinkTarget", "HyperLinkName")


def entries_in(place):
    """The paragraphs of a place, without the numbers a style puts before them."""
    return [entry.rpartition("\t")[2] for entry in place.String.replace("\r\n", "\n").split("\n")]


def closest(paragraph, entries):
    return max(entries, key=lambda entry: SequenceMatcher(None, paragraph, entry, False).ratio())


class Comment:
    """A comment as it was, and the citations it starts and ends in, if any."""

    PROPERTIES = ("Author", "Initials", "Content", "DateTimeValue", "Resolved", "ParaId", "ParaIdParent")

    def __init__(self, field):
        self.stand(field)
        self.name, self.parent = field.Name, field.ParentName
        self.ranged = bool(field.getAnchor().String)
        self.properties = {name: field.getPropertyValue(name) for name in self.PROPERTIES}
        self.start = self.end = None

    def stand(self, field):
        anchor = field.getAnchor()
        self.field = field
        self.before = anchor.getText().createTextCursorByRange(anchor.getStart())
        self.after = anchor.getText().createTextCursorByRange(anchor.getEnd())


class Comments:
    """The document's comments, which Writer drops with the text they are on."""

    def __init__(self, document):
        self.document = document
        self.all = [Comment(field) for field in iterate(document.getTextFields())
                    if field.supportsService(TEXT + "textfield.Annotation")]
        self.made = {}

    def lift(self, place):
        """Takes away the comments that start or end in a place, to be put back
        on the new text there."""
        text = place.getText()
        lifted = []
        for comment in self.all:
            if comment.before.getText() != text:
                continue
            starts = text.compareRegionStarts(place, comment.before)
            ends = text.compareRegionEnds(comment.after, place)
            if (text.compareRegionStarts(comment.before, place.getEnd()) <= 0
                    or text.compareRegionStarts(place, comment.after) <= 0 or starts < 0 and ends < 0):
                continue
            # What the person marked, unless it goes on outside.
            comment.outside = starts < 0, ends < 0
            comment.words = comment.field.getAnchor().String
            paragraph = text.createTextCursorByRange(comment.before)
            paragraph.gotoStartOfParagraph(False)
            paragraph.gotoEndOfParagraph(True)
            comment.paragraph = paragraph.String
            lifted.append(comment)
        listed = entries_in(place) if lifted else []
        for comment in lifted:
            its = closest(comment.paragraph, listed)
            comment.others = [entry for entry in listed if entry != its]
            comment.field.dispose()
        return lifted

    def put(self, comment, place):
        """Puts a comment back on the same words of the new text, or else on
        the entry most like its own, or on the citation. When its entry is
        gone it goes on the whole list, never on another work."""
        text = place.getText()
        begins, ends = comment.outside
        paragraphs = place.String.replace("\r\n", "\n").split("\n")
        left = [entry for entry in entries_in(place) if entry not in comment.others]
        if left:
            best = entries_in(place).index(closest(comment.paragraph, left))
            skip = sum(length(before) + 1 for before in paragraphs[:best])
            words, at = paragraphs[best], 0
            if comment.words and comment.words in words:
                at, words = length(words[:words.index(comment.words)]), comment.words
            target = part(text, place.getStart(), skip + at, length(words))
        else:
            comment.ranged = True
            target = text.createTextCursorByRange(place)
        if begins or ends:
            start = comment.before if begins else place.getStart()
            stop = comment.after if ends else place.getEnd()
            target = text.createTextCursorByRange(start)
            target.gotoRange(stop, True)
        if not comment.ranged:
            target.collapseToEnd()
        self.make(comment, target)

    def make(self, comment, target):
        made = self.document.createInstance(TEXT + "textfield.Annotation")
        for name, value in comment.properties.items():
            made.setPropertyValue(name, value)
        target.getText().insertTextContent(target, made, comment.ranged and bool(target.String))
        self.made[comment.name] = comment.parent, made
        comment.stand(made)  # The next citation it is on finds it there.

    def answer(self):
        """A reply knows its comment by name, and those made anew have new ones."""
        for parent, made in self.made.values():
            if parent:
                made.ParentName = self.made[parent][1].Name if parent in self.made else parent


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


class Place:
    """Where the window's cursor stood. Words typed since then follow it, and a
    citation still goes before them."""

    def __init__(self, document):
        self.controller = document.getCurrentController()
        view = self.controller.getViewCursor()
        self.text = view.getText()
        end = view.getEnd()
        # A cursor that stands here goes along with what is typed. The one a sign back stays.
        self.left = self.text.createTextCursorByRange(end)
        self.first = not self.left.goLeft(1, False)
        self.before = self.reading(end)
        # The sign after it stays behind what is typed, and goes when the words here are deleted.
        self.right = self.text.createTextCursorByRange(end)
        self.last = not self.right.goRight(1, True)
        self.after = self.right.String
        self.right.collapseToEnd()

    def reading(self, end):
        """The words of the paragraph up to `end`, and the sign just before it."""
        line = self.text.createTextCursorByRange(end)
        line.gotoStartOfParagraph(True)
        sign = self.text.createTextCursorByRange(end)
        sign.goLeft(1, True)
        return line.String, sign.String

    def find(self):
        """The place, or None if what is around it is not what it was."""
        spot = self.text.createTextCursorByRange(self.text.getStart() if self.first else self.left)
        if not self.first and not spot.goRight(1, False):
            return None
        if self.reading(spot) != self.before:
            return None
        if not self.last:
            since = self.text.createTextCursorByRange(spot)
            since.gotoRange(self.right, True)
            if self.text.compareRegionStarts(spot, self.right) != 1 or not since.String.endswith(self.after):
                return None
        return spot


class Writer:
    """`at` names a body paragraph for the headless runner; `live` puts new
    fields at the cursor in the document's window instead, or at `place`."""

    def __init__(self, document, at=None, live=False, context=None, place=None):
        self.document = document
        self.context = context or uno.getComponentContext()
        self.body = document.getText()
        self.at = at
        self.live = live
        # What `lend` holds as Word fields, and the name of its Undo step.
        self.lent = []
        self.lending = ""
        self.left = []  # The codes of those that stay text in that file.
        self.survey = None  # What only `apply` changes.
        self.from_deleted_note = set()
        self.made_note = False  # Whether the last citation got a new note, which typing leaves.
        self.pending = None
        self.typed = None
        self.links = None
        self.properties = document.getDocumentProperties().getUserDefinedProperties()
        self.snapshot = None
        if live:
            self.controller = document.getCurrentController()
            self.selection = None  # As with a frame or a picture selected.
            with suppress(Exception):
                view = self.controller.getViewCursor()
                self.selection = (view.getText(), view.getStart(), view.getEnd())
        # Set when the cursor has gone on since Return, as when the person typed on.
        self.place_left = place is not None and not self.stands(place)
        if self.place_left:
            spot = None
            with suppress(Exception):
                spot = place.find()
            self.selection = spot and (spot.getText(), spot, spot)

    def stands(self, place):
        """Whether the window's cursor is still at `place`, with the same words before it."""
        try:
            text, _, end = self.selection
            return (text == place.text and place.reading(end) == place.before
                    and text.compareRegionEnds(place.find(), end) == 0)
        except Exception:  # The place is gone, or the cursor is in another text.
            return False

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

    def way(self, place):
        """The steps that lead to a place from the main text, each a text and a
        place in it: a note or a frame is stepped into where it is anchored.
        None for a header or footer, which is on many pages. And whether the
        place can't hold a note."""
        way, fixed = [], False
        while True:
            text = place.getText()
            if text == self.body:
                return [(text, place), *way], fixed
            holder = place.TextFrame
            if holder is not None:
                fixed = True
            elif text.supportsService(TEXT + "Footnote"):  # An endnote is one too.
                holder = text
            else:
                try:  # A table's cells are part of the text around it.
                    # Newer Writers compare a place with itself in any text.
                    self.body.compareRegionStarts(place, self.body.getStart())
                    return [(self.body, place), *way], fixed
                except Exception:
                    return None, True
            way.insert(0, (holder, place))
            place = holder.getAnchor()

    @staticmethod
    def order(left, right):
        """Which of two ways comes first in the document, headers last."""
        if left is None or right is None:
            return (left is None) - (right is None)
        for (text, one), (_, other) in zip(left, right):
            try:
                order = text.compareRegionStarts(other, one)
            except Exception:  # In two frames that are anchored at one place.
                return 0
            if order:
                return order
        return 0

    def look_over(self):
        if self.survey is None:
            self.survey = Survey(self.document, remember(self.document) if self.live else ())
        return self.survey

    def locations(self, held):
        """Fields in reading order with their current note kind and number."""
        numbers = {}
        for prefix, collection in (("n", self.document.getFootnotes()), ("e", self.document.getEndnotes())):
            for index, note in enumerate(entries(collection), 1):
                numbers[prefix, note.ReferenceId] = index

        located = []
        for code, obj in held:
            anchor = obj.getAnchor()
            way, fixed = self.way(anchor)
            story, note = "b", 0
            for text, _ in way or ():
                if text != self.body and text.supportsService(TEXT + "Footnote"):
                    story = "e" if text.supportsService(TEXT + "Endnote") else "n"
                    note, fixed = numbers[story, text.ReferenceId], False
            located.append((way, story, note, fixed, anchor, obj, code))

        return sorted(located, key=cmp_to_key(lambda left, right: self.order(left[0], right[0])))

    def each_field(self):
        held = from_word(self.document, self.look_over().word)
        for prefix, contents in (("ZOTERO_ITEM ", self.document.getReferenceMarks()),
                                 (BIBLIOGRAPHY, self.document.getTextSections())):
            # Undo can list one mark twice. A name shared by two marks is unsafe to delete.
            names = [name for name in contents.getElementNames() if name.startswith(prefix)]
            marks = {name: contents.getByName(name) for name in dict.fromkeys(names)}
            if len(names) != len(marks):
                for obj in entries(contents):
                    if obj.Name in marks and obj != marks[obj.Name]:
                        raise WriterError("field-changed")
            held.extend(marks.items())
        counts = {}
        for _, story, note, fixed, anchor, obj, code in self.locations(held):
            key = (story, note)
            counts[key] = counts.get(key, 0) + 1
            prefix = f"{story}{note}." if note else story
            text = anchor.String
            field = {"id": f"{prefix}{counts[key]}", "code": code, "note": note,
                     "text": text[:own(code, text)]}
            if fixed:
                field["fixed"] = True
            if code in self.survey.held:
                field["held"] = True
                if cause := self.survey.held[code]:
                    field["cause"] = cause
            elif code in self.survey.deleted and code not in self.from_deleted_note:
                # Redo can lose a deletion on in-place replacement. A note move
                # carries the whole redline and its comments with the citation.
                field["held"], field["cause"] = True, "revision"
                if not note and not fixed and code in self.survey.tracked:
                    field["move_only"] = True
            yield field, obj

    def texts(self):
        """The main text by paragraph, for the citations that are only typed there."""
        self.typed = Typed(self.document)
        return [paragraph["text"] for paragraph in self.typed.paragraphs]

    def locate(self, cites, ids=None):
        """What each typed citation stands in, and how many fields are before it."""
        ways = [self.way(obj.getAnchor())[0] for _, obj in self.fields()]
        places = []
        for paragraph, cite, nth in cites:
            kind, place, pieces, start = self.typed.find(paragraph, cite, nth)
            looks = self.typed.looks(paragraph, pieces, start, len(cite)) if place else None
            if looks is None:
                places.append({"kind": "formatted" if kind == "text" else kind})
                continue
            way, low, high = self.way(place)[0], 0, len(ways)
            while low < high:
                middle = (low + high) // 2
                if self.order(ways[middle], way) < 0:
                    low = middle + 1
                else:
                    high = middle
            places.append({"kind": kind, "before": low, "italic": looks[0], "plain": looks[1]})
        if ids:
            texts = [paragraph["text"] for paragraph in self.typed.paragraphs]
            self.links = (ids, cites, texts, places)
        return places

    def links_now(self, edits):
        """Only the selected words in the exact places seen in the review."""
        if not self.links:
            return []
        (ids, cites, texts, places), self.links = self.links, None
        if texts != self.texts() or places != self.locate(cites) or len(ids) != len(cites):
            raise WriterError("typed-changed")
        links = []
        for name, cite in zip(ids, cites):
            kind, place = self.typed.find(*cite)[:2]
            edit = next((e for e in edits if e["id"] == name), None)
            if kind != "text" or not edit or not edit["code"].startswith(CITATION) or place.String != cite[1]:
                raise WriterError("typed-changed")
            links.append((place, edit))
        return links

    def state(self, fields):
        return {"document": self.document.RuntimeUID, "properties": read_prefs(self.properties),
                "fields": [field for field, _ in fields]}

    def read(self):
        self.snapshot = self.state(self.fields())
        return self.snapshot

    def check(self):
        # A link or a deletion can change without changing a single character.
        self.survey = None
        fields = self.fields()
        if self.snapshot != self.state(fields):
            raise WriterError("field-changed")
        if self.document.isReadonly():
            raise WriterError("read-only")
        return fields

    def cursor(self):
        """Where a new field goes in the open window: the end of the selection,
        in the main text, a table, a frame or a note."""
        controller = self.document.getCurrentController()
        if controller != self.controller or self.selection is None:
            raise WriterError("selection")
        view = controller.getViewCursor()
        text, start, end = self.selection
        if self.way(end)[0] is None:
            raise WriterError("selection")
        if not self.place_left and (view.getText() != text or text.compareRegionStarts(view.getStart(), start)
                                    or text.compareRegionStarts(view.getEnd(), end)):
            raise WriterError("selection")
        return text.createTextCursorByRange(end)

    def selected(self):
        """Exactly one whole citation, or a caret strictly inside one."""
        cursor = self.cursor()
        text, start, _ = self.selection
        cursor.gotoRange(start, True)  # cursor() checks both ends but returns the insertion point.
        selected = None
        for field, obj in self.fields():
            if not field["code"].startswith(CITATION):
                continue
            outer = self.span(field, obj.getAnchor())
            if not self.holds(text, outer, cursor):
                continue
            edges = (text.compareRegionStarts(outer, cursor), text.compareRegionEnds(outer, cursor))
            if (0 not in edges if cursor.isCollapsed() else edges == (0, 0)):
                if selected is not None:
                    raise WriterError("not-in-citation")
                selected = field
        if selected is None:
            raise WriterError("not-in-citation")
        return selected

    def on_citation(self):
        """Whether the cursor is in a citation, or selects one whole. At its edge a new one goes beside it."""
        try:
            cursor = self.cursor()
        except WriterError:
            return False
        text, start, end = self.selection
        cursor.gotoRange(start, False)
        cursor.gotoRange(end, True)
        for field, obj in self.fields():
            anchor = obj.getAnchor()
            # One pasted from Word is still a field of Word, which Edit Citation turns into a mark.
            if not bare(field["code"]).startswith(CITATION) or not self.holds(text, anchor, cursor):
                continue
            # A mark grows over words typed at its end. Looking it over takes longer, so only here.
            with self.still():
                self.look_over()
            outer = self.span(field, anchor)
            if not self.holds(text, outer, cursor):
                return False
            edges = (text.compareRegionStarts(outer, cursor), text.compareRegionEnds(outer, cursor))
            return 0 not in edges or edges == (0, 0) and not cursor.isCollapsed()
        return False

    @staticmethod
    def holds(text, outer, inner):
        """Whether one place in a text is inside another, or the same."""
        try:
            return text.compareRegionStarts(outer, inner) >= 0 and text.compareRegionEnds(outer, inner) <= 0
        except Exception:  # They are not in one text.
            return False

    def insertion(self, fields, bibliography=False):
        cursor = self.cursor() if self.live else self.paragraph_cursor()
        if not bibliography:
            self.step_out(cursor, fields)
            section = cursor.TextSection
            if section and section.Name.startswith(BIBLIOGRAPHY):
                raise WriterError("selection")
        return cursor

    def preceding(self):
        return self.character(self.insertion(self.check()), "goLeft")

    def beside(self):
        cursor = self.insertion(self.check())
        return [self.character(cursor, step) for step in ("goLeft", "goRight")]

    @staticmethod
    def character(cursor, step):
        beside = cursor.getText().createTextCursorByRange(cursor)
        getattr(beside, step)(1, True)
        # A note's number, or anything else that is raised, is said as Word says a note's.
        raised = beside.Footnote or beside.Endnote or beside.String.strip() and beside.CharEscapement > 0
        return "\x02" if raised else beside.String

    def project(self, name, bibliography, footnote, heading=None, space="", space_after=""):
        fields = self.check()
        cursor = self.insertion(fields, bibliography)
        way, fixed = self.way(cursor)
        anchor = way[0][1].getEnd() if bibliography and len(way) == 2 and not fixed else cursor
        point = self.way(anchor)[0]
        at = sum(self.order(self.way(obj.getAnchor())[0], point) < 0 for _, obj in fields)
        note = 0
        new = footnote and not fixed and len(way) == 1
        if new:
            note = 1 + sum(self.order(self.way(item.getAnchor())[0], point) < 0
                           for item in entries(self.document.getFootnotes()))
        elif not bibliography:
            for text, _ in way:
                if text != self.body and text.supportsService(TEXT + "Footnote"):
                    notes = self.document.getEndnotes() if text.supportsService(TEXT + "Endnote") else self.document.getFootnotes()
                    note = next(i for i, item in enumerate(entries(notes), 1) if item.ReferenceId == text.ReferenceId)
        name = renamed(name)
        if bibliography and self.wants_heading(anchor, heading):
            # The list remembers the heading that comes with it.
            name = name.replace("{", '{"ibisHeading":%s,' % json.dumps(heading.strip(), ensure_ascii=False), 1)
        self.pending = (name, bibliography, footnote, heading, space, space_after)
        planned = [dict(field) for field, _ in fields]
        if new:
            for field in planned[at:]:
                if field["id"].startswith("n"):
                    field["note"] += 1
        planned.insert(at, dict(id="pending", code=name, note=note, text="", fixed=fixed))
        return planned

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

    def place(self, cursor, name, bibliography, footnote, heading=None, space="", space_after=""):
        text = cursor.getText()
        way, fixed = self.way(cursor)
        if bibliography:
            # A note's position in the manuscript is its body reference.
            if len(way) == 2 and not fixed:
                cursor = way[0][1].getEnd()
            if cursor.getText() != self.body:
                raise WriterError("selection")
            cursor = self.under_heading(self.body.createTextCursorByRange(cursor), heading)
        elif footnote and not fixed and len(way) == 1:
            self.made_note = True
            note = self.document.createInstance(TEXT + "Footnote")
            text.insertTextContent(cursor, note, False)
            cursor = note.createTextCursor()
        elif space or space_after:
            text.insertString(cursor, space + space_after, False)
            cursor.collapseToEnd()
            cursor.goLeft(len(space_after), False)
        self.attach(cursor, name, bibliography)
        return next(pair for pair in self.fields() if pair[0]["code"] == name)

    def step_out(self, cursor, fields):
        """A citation goes after the one the cursor is in, not into its text."""
        text = cursor.getText()
        for field, obj in fields:
            if field["code"].startswith(CITATION):
                span = self.span(field, obj.getAnchor())
                if (self.holds(text, span, cursor) and text.compareRegionStarts(span, cursor)
                        and text.compareRegionEnds(span, cursor)):
                    cursor.gotoRange(span.getEnd(), False)
                    return

    def span(self, field, anchor):
        """A citation's own text, without what its mark grew over."""
        end = own(field["code"], anchor.String)
        if end is not None:
            size = length(anchor.String[:end])
        elif field["code"] in self.survey.more or not (size := self.survey.grown.get(field["code"])):
            return anchor
        return part(anchor.getText(), anchor.getStart(), 0, size)

    def trim(self, field, obj):
        """The field's mark, on its own text only."""
        if not field["code"].startswith(CITATION) or not obj.supportsService(TEXT + "ReferenceMark"):
            return obj
        anchor = obj.getAnchor()
        span = self.span(field, anchor)
        if span is anchor:
            return obj
        self.loosen(obj)
        return self.attach(span, field["code"], False)

    def lines_at(self, cursor):
        """The cursor's paragraph, its text, and the text of the one above it."""
        text = cursor.getText()
        paragraph = text.createTextCursorByRange(cursor)
        paragraph.gotoStartOfParagraph(False)
        paragraph.gotoEndOfParagraph(True)
        above = self.above(paragraph)
        return paragraph, paragraph.String.strip(), above.String.strip() if above else ""

    def above(self, place):
        """The paragraph before the one that `place` starts in."""
        above = place.getText().createTextCursorByRange(place.getStart())
        above.gotoStartOfParagraph(False)
        # From the start of a section, gotoPreviousParagraph passes one paragraph over.
        if not above.goLeft(1, False):
            return None
        above.gotoStartOfParagraph(True)
        return above

    def wants_heading(self, cursor, heading):
        named = (heading or "").strip().casefold()
        _, here, above = self.lines_at(cursor)
        return bool(named) and here.casefold() != named and (bool(here) or above.casefold() != named)

    def write_heading(self, place, heading):
        """The heading Ibis wrote right above a list, while it still says so."""
        above = self.above(place)
        if not above or above.String != heading["was"]:
            return
        paragraph = next(iterate(above))
        if any(portion.TextPortionType != "Text" for portion in iterate(paragraph)):
            return
        if heading["now"]:
            above.String = heading["now"]
        else:
            paragraph.dispose()

    def under_heading(self, cursor, heading):
        """A new paragraph for a bibliography after the cursor's paragraph, under
        `heading` in Heading 1, as Word's bibliography is. A heading with that
        text already at the cursor, or just above an empty line, is used as it is."""
        text = cursor.getText()
        paragraph, here, above_text = self.lines_at(cursor)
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
                groups.setdefault(field["id"] if notes else field["id"].split(".")[0], []).append((field, obj))
        noted = [note.getAnchor() for note in entries(self.document.getFootnotes())]
        places, earlier = [], 0
        for group in groups.values():
            at, outside = self.around(notes, group)
            # Both come in document order, so a long paper is walked once.
            while earlier < len(noted) and self.body.compareRegionStarts(noted[earlier], at) > 0:
                earlier += 1
            places.append({"ids": [field["id"] for field, _ in group], "before": self.before(at), "notes_before": earlier, "outside": outside})
        return places

    def around(self, notes, group):
        """Where the citations stand in the text, and what else their note holds."""
        anchors = [self.span(field, mark.getAnchor()) for field, mark in group]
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
            names = [mark.Name for _, mark in group]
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
            comments = Comments(self.document)
            for step in steps:
                if step["step"] == "to-note":
                    self.to_note(*fields[step["id"]], step["remove"], comments)
                else:
                    self.to_text([(*fields[one["id"]], one["before"]) for one in step["citations"]], comments)
            comments.answer()
        self.survey = None

    def to_note(self, field, obj, remove, comments):
        anchor = self.span(field, obj.getAnchor())
        change = self.tracked(self.changes(), anchor)
        if field.get("move_only") and (not change or change[0] != "Delete"):
            raise WriterError("field-changed")
        held = comments.lift(anchor)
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
        place = text.createTextCursorByRange(note.getAnchor())
        if change:
            place.makeRedline(*change)
        for comment in held:  # Writer has no comment over just a note's number.
            comments.make(comment, text.createTextCursorByRange(place.getEnd()))

    def to_text(self, citations, comments):
        note = citations[0][1].getAnchor().getText()
        place = note.getAnchor()
        change = self.tracked(self.changes(), place)
        held = comments.lift(place)
        text = place.getText()
        cursor = text.createTextCursorByRange(place.getStart())
        # The old marks go first: two marks cannot share a name.
        note.dispose()
        written, first = [], None
        for field, _, before in citations:
            text.insertString(cursor, before, False)
            cursor.collapseToEnd()
            cursor.String = field["text"]
            first = first or cursor.getStart()
            written.append((text.createTextCursorByRange(cursor), field["code"]))
            cursor.collapseToEnd()
        cursor.gotoRange(first, True)
        if change:
            cursor.makeRedline(*change)
            if change[0] == "Delete":
                self.from_deleted_note.update(code for _, code in written)
        for comment in held:
            comments.put(comment, cursor)
        for cursor, code in written:
            self.attach(cursor, code, False)

    # Puts the window's cursor just after a field, or after the note made for it, as typing continues there.
    def after(self, mark):
        place = mark.getAnchor()
        if self.made_note:
            place = place.getText().getAnchor()
        self.document.getCurrentController().getViewCursor().gotoRange(place.getEnd(), False)

    def apply(self, prefs, edits):
        fields = {field["id"]: (field, obj) for field, obj in self.check()}
        placed = None
        links = self.links_now(edits)
        edits = [edit for edit in edits if not edit["id"].startswith("typed-")]
        leaving = [edit for edit in edits if edit["code"].strip().startswith(WORD)]
        # Refuse the whole change before placing a mark or trimming an earlier one.
        for edit in edits:
            if edit["id"] == "pending" and self.pending and edit["expect"] == self.pending[0]:
                continue
            if edit["id"] not in fields or fields[edit["id"]][0]["code"] != edit["expect"]:
                raise WriterError("field-changed")
            if not leaving and fields[edit["id"]][0].get("move_only") and not edit.get("code_only"):
                raise WriterError("kept-held")
        with self.changing():
            if self.pending:
                pending, self.pending = self.pending, None
                if not any(edit["id"] == "pending" for edit in edits):
                    raise WriterError("field-changed")
                fields["pending"] = self.place(self.insertion(fields.values(), pending[1]), *pending)
            # Work backwards so the next range cannot grow over the previous one.
            for place, edit in reversed(links):
                if not edit.get("code_only"):
                    self.write_text(place, edit["paragraphs"])
                self.attach(place, edit["code"], False)
            if leaving:
                # A Word field made here would lose the note or picture in it.
                whole = [edit for edit in leaving if edit["expect"] not in self.survey.more]
                self.left = [edit["code"] for edit in leaving if edit not in whole]
                self.lend([(edit["code"], fields[edit["id"]][1]) for edit in whole])
            else:
                for edit in edits:
                    field, obj = fields[edit["id"]]
                    fields[edit["id"]] = field, self.trim(field, obj)
                self.keep_codes(self.survey.word)
                commented = any(edit["expect"] in self.survey.commented for edit in edits)
                comments = Comments(self.document) if commented else None
                for edit in edits:
                    mark = self.write(fields[edit["id"]][1], edit, comments)
                    if edit["id"] == "pending":
                        placed = mark
                if comments:
                    comments.answer()
            self.survey = None
            if prefs is not None:
                self.write_prefs(prefs)
        # The person who has typed on stays where they are.
        if placed is not None and not self.place_left:
            with suppress(Exception):  # A cursor that cannot move does not undo the edit.
                self.after(placed)
        return []

    def keep_codes(self, fields):
        codes = [code for code, _ in fields]
        if any(codes):
            self.document.getUndoManager().addUndoAction(UndoCodes(self.document, codes))

    def write_prefs(self, prefs):
        before = read_prefs(self.properties)
        # Undo knows the old ones before the first of them goes.
        self.document.getUndoManager().addUndoAction(UndoPreferences(self.properties, before, prefs))
        set_prefs(self.properties, prefs)

    def unlink(self, until):
        """Take off the marks and wrappers without writing any text."""
        document = self.document
        if document.isReadonly():
            raise WriterError("read-only")
        import time
        self.check()
        if time.time() * 1000 >= until:
            raise WriterError("field-changed")
        fields = fields_from_word(document)
        pasted = from_word(document, fields)
        if not pasted and not has_marks(document):
            raise WriterError("refusal-no-citations")
        with self.changing():
            if pasted:
                self.keep_codes(fields)
                for _, field in reversed(pasted):
                    self.unwrap(field)
            sections = document.getTextSections()
            for name in sections.getElementNames():
                if name.startswith(BIBLIOGRAPHY):
                    self.unwrap(sections.getByName(name))
            # One prefix takes them all, even when one name starts with another.
            if any(name.startswith(CITATION) for name in document.getReferenceMarks().getElementNames()):
                self.delete_marks(CITATION)
            if has_marks(document) or pasted and from_word(document):
                raise WriterError("failed")
            self.write_prefs([])
        self.survey = None  # It still holds the fields that are gone.

    @contextmanager
    def without_undo(self):
        manager = self.document.getUndoManager()
        manager.lock()
        try:
            yield
        finally:
            manager.unlock()

    def changes(self):
        return [change for change in iterate(self.document.getRedlines())
                if change.RedlineType in ("Insert", "Delete")]

    @staticmethod
    def tracked(changes, anchor):
        """The tracked insertion or deletion the whole range is part of."""
        text = anchor.getText()
        for change in changes:
            start, end = change.RedlineStart, change.RedlineEnd
            if start.getText() != text or end.getText() != text:
                continue
            if text.compareRegionStarts(start, end) < 0:  # As when a selection is made backwards.
                start, end = end, start
            if text.compareRegionStarts(start, anchor) >= 0 and text.compareRegionEnds(anchor, end) >= 0:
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
        for held in comments.all:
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
            comments.make(held, end)
        comments.answer()

    def lend(self, leaving):
        """Holds the citations as Word fields for the moment a file is saved.
        Writer cannot undo a field an extension adds, so the empty fields go
        in and out unrecorded, and one Undo in between returns the rest."""
        ready = []
        changes = self.changes()
        comments = Comments(self.document)
        for index, ((code, obj), following) in enumerate(zip(leaving, [*leaving[1:], (None, None)])):
            anchor = self.up_to(obj, following[1])
            whole = self.tracked(changes, anchor)
            copied = []
            for paragraph, portions in paragraphs(anchor.getText().createTextCursorByRange(anchor)):
                copied.append((direct(paragraph, PARAGRAPH), []))
                for portion in portions:
                    self.touch(comments.all, portion, anchor, index)
                    if portion.String:
                        copied[-1][1].append((portion.String, direct(portion, CHARACTER),
                                              None if whole else self.tracked(changes, portion)))
            ready.append((code, obj, whole, copied))
        with self.without_undo():
            for code, obj, *_ in ready:
                anchor = obj.getAnchor()
                field = self.document.createInstance(TEXT + "Fieldmark")
                anchor.getText().insertTextContent(anchor.getStart(), field, False)
                self.lent.append(field)
                set_code(field, code)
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
        """Everything as it was before `lend`, once the file is written. Whether
        a citation stays a Word field, as when something else came in between:
        it is live in that form too, and the next command brings it back."""
        manager = self.document.getUndoManager()
        if manager.isUndoPossible() and manager.getCurrentUndoActionTitle() == self.lending:
            manager.undo()
            manager.clearRedo()
        lent, self.lent, kept = self.lent, [], False
        with self.without_undo():
            for field in lent:
                try:
                    if field.getAnchor().String:
                        kept = True
                    else:
                        field.dispose()
                except Exception:
                    kept = True
        return kept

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
        return obj

    def loosen(self, obj):
        """Takes a citation's mark off its text, which stays as it is."""
        marks = self.document.getReferenceMarks()
        old = obj.Name
        if any(name != old and name.startswith(old) for name in marks.getElementNames()):
            raise WriterError("field-changed")
        self.delete_marks(old)
        if marks.hasByName(old):
            raise WriterError("field-changed")

    def delete_marks(self, prefix):
        dispatch = self.context.ServiceManager.createInstanceWithContext(
            "com.sun.star.frame.DispatchHelper", self.context)
        dispatch.executeDispatch(self.document.getCurrentController().getFrame(), ".uno:DeleteFields", "", 0,
                                 (property_value("TypeName", "SetRef"), property_value("NamePrefix", prefix)))

    def write(self, obj, edit, comments=None):
        if edit.get("heading"):
            self.write_heading(obj.getAnchor(), edit["heading"])
        if not edit["code"]:
            if edit["expect"] in self.survey.commented or edit["expect"] in self.survey.tracked:
                raise WriterError("field-changed")
            if edit.get("text") and edit["text"] == obj.getAnchor().String:
                self.loosen(obj)
            else:
                self.unwrap(obj).String = edit.get("text", "")
            return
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
            # A reference mark's name is fixed once attached.
            self.loosen(obj)
        else:
            change = self.tracked(self.changes(), cursor) if edit["expect"] in self.survey.tracked else None
            held = comments.lift(cursor) if edit["expect"] in self.survey.commented else ()
            bold = self.survey.bold.get(edit["expect"], ())
            original = cursor.String if bold else ""
            self.write_text(cursor, edit["paragraphs"])
            if bold:
                restore_weight(cursor, original, bold)
            if change:
                cursor.makeRedline(*change)
            for comment in held:
                comments.put(comment, cursor)
            if bibliography:
                indent = edit.get("indent", {})
                cursor.ParaIsAutoFirstLineIndent = False
                # UNO uses hundredths of a millimetre; the engine uses points.
                cursor.ParaLeftMargin = round(indent.get("left_points", 0) * 2540 / 72)
                cursor.ParaFirstLineIndent = round(indent.get("first_line_points", 0) * 2540 / 72)
        return self.attach(cursor, edit["code"], bibliography)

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
