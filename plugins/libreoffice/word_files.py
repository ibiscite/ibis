# SPDX-License-Identifier: MIT
# Drive a private, headless Writer that has the Ibis add-on through opening,
# changing and saving Word files, and print what each document then holds.

from contextlib import suppress
import json
from pathlib import Path
import re
import sys
import time
import xml.etree.ElementTree as ElementTree
from zipfile import ZIP_DEFLATED, ZipFile

from writer import office, property_value
import unohelper  # noqa: E402 (writer loads UNO)
from com.sun.star.document import XDocumentEventListener  # noqa: E402
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK  # noqa: E402
from ibis_writer import CITATION, Writer, everything, fields_from_word, iterate, read_prefs, set_code

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
NAMES = {
    "w": W[1:-1],
    "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
}
PARTS = "http://schemas.openxmlformats.org/package/2006/"
OFFICE = NAMES["r"]
CONTENT = "application/vnd.openxmlformats-officedocument."
FILTERS = {".docx": "MS Word 2007 XML", ".rtf": "Rich Text Format", ".odt": "writer8", ".doc": "MS Word 97"}


def escape(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def run(text, formatting=""):
    return f'<w:r><w:rPr>{formatting}</w:rPr><w:t xml:space="preserve">{escape(text)}</w:t></w:r>'


def field(code, results):
    """A Word field, its result the given paragraphs of runs."""
    def char(kind):
        return f'<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>'
    start = (f'{char("begin")}<w:r><w:instrText xml:space="preserve">{escape(code)}</w:instrText></w:r>'
             f'{char("separate")}')
    return start + "</w:p><w:p>".join(results) + char("end")


def word_file(path, document):
    """Writes the Word file of a fixture: its citations, each after some text
    of its own and with its first letter in italics, and its bibliography."""
    body, notes = [], []
    for index, cited in enumerate(document["fields"], 1):
        lines = cited["text"].rstrip("\r").split("\r")
        held = field(cited["code"], [run(line[:1], "<w:i/>") + run(line[1:]) for line in lines])
        if "ZOTERO_BIBL" in cited["code"]:
            body.append(f"<w:p>{held}</w:p>")
        elif cited["note"]:
            notes.append(f'<w:footnote w:id="{index}"><w:p><w:r><w:footnoteRef/></w:r>{run(" ")}{held}</w:p></w:footnote>')
            body.append(f'<w:p>{run("Invented words")}<w:r><w:footnoteReference w:id="{index}"/></w:r>{run(".")}</w:p>')
        else:
            body.append(f'<w:p>{run("Invented words ")}{held}{run(" and more.")}</w:p>')
    spaces = " ".join(f'xmlns:{name}="{url}"' for name, url in NAMES.items())
    pieces = [document["prefs"][at:at + 255] for at in range(0, len(document["prefs"]), 255)]
    types = [("word/document.xml", f"{CONTENT}wordprocessingml.document.main+xml"),
             ("word/footnotes.xml", f"{CONTENT}wordprocessingml.footnotes+xml"),
             ("docProps/custom.xml", f"{CONTENT}custom-properties+xml")]
    files = {
        "[Content_Types].xml": f'<Types xmlns="{PARTS}content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        + "".join(f'<Override PartName="/{part}" ContentType="{kind}"/>' for part, kind in types) + "</Types>",
        "_rels/.rels": f'<Relationships xmlns="{PARTS}relationships">'
        f'<Relationship Id="r1" Type="{OFFICE}/officeDocument" Target="word/document.xml"/>'
        f'<Relationship Id="r2" Type="{OFFICE}/custom-properties" Target="docProps/custom.xml"/></Relationships>',
        "word/_rels/document.xml.rels": f'<Relationships xmlns="{PARTS}relationships">'
        f'<Relationship Id="r1" Type="{OFFICE}/footnotes" Target="footnotes.xml"/></Relationships>',
        "word/document.xml": f'<w:document {spaces}><w:body>{"".join(body)}<w:p>{run("The end.")}</w:p></w:body></w:document>',
        "word/footnotes.xml": f'<w:footnotes {spaces}>{"".join(notes)}</w:footnotes>',
        "docProps/custom.xml": '<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties"'
        ' xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">' + "".join(
            f'<property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="{pid}" name="ZOTERO_PREF_{pid - 1}">'
            f"<vt:lpwstr>{escape(piece)}</vt:lpwstr></property>" for pid, piece in enumerate(pieces, 2)) + "</Properties>",
    }
    with ZipFile(path, "w", ZIP_DEFLATED) as archive:
        for name, text in files.items():
            archive.writestr(name, '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' + text)


def word_fields(path):
    """What Word would find in the file: each field's code, its text, the parts
    of it in italics, inserted and deleted, and the preferences."""
    found = []
    with ZipFile(path) as archive:
        for part in ("word/document.xml", "word/footnotes.xml"):
            if part not in archive.namelist():
                continue
            state, code, text, italic = None, "", "", ""
            root = ElementTree.fromstring(archive.read(part))
            inserted = {text for change in root.iter(W + "ins") for text in change.iter(W + "t")}
            for node in root.iter():
                if node.tag == W + "p" and state == "separate":
                    text += "\n"
                elif node.tag == W + "r":
                    slanted = node.find(f"{W}rPr/{W}i")
                    slanted = slanted is not None and slanted.get(W + "val", "true") not in ("false", "0")
                elif node.tag == W + "fldChar":
                    state = node.get(W + "fldCharType")
                    if state == "begin":
                        code, text, italic, changed = "", "", "", ["", ""]
                    elif state == "end":
                        found.append({"code": code.strip(), "text": text, "italic": italic, "note": "foot" in part,
                                      "changed": changed})
                elif node.tag == W + "instrText" and state == "begin":
                    code += node.text or ""
                elif node.tag == W + "t" and state == "separate":
                    text += node.text or ""
                    changed[0] += (node.text or "") if node in inserted else ""
                    italic += (node.text or "") if slanted else ""
                elif node.tag == W + "delText" and state == "separate":
                    changed[1] += node.text or ""
        custom = archive.read("docProps/custom.xml").decode() if "docProps/custom.xml" in archive.namelist() else ""
    return {"fields": found, "type": re.findall(r"fieldType&quot; value=&quot;(\w+)|fieldType\" value=\"(\w+)", custom)}


def holds(document):
    """What the open document holds."""
    return {
        "marks": [{"code": found["code"], "text": found["text"].replace("\r\n", "\n"), "note": found["note"]}
                  for found, _ in Writer(document).fields()],
        "type": re.findall(r'fieldType" value="(\w+)', "".join(value for _, value in read_prefs(
            document.getDocumentProperties().getUserDefinedProperties()))),
        "text": document.getText().getString().replace("\r\n", "\n"),
        "modified": document.isModified(),
        "undo": list(document.getUndoManager().getAllUndoActionTitles()),
        "redo": list(document.getUndoManager().getAllRedoActionTitles()),
    }


def comments(document):
    """What each comment says, and about what."""
    return sorted((field.Content, field.getAnchor().getString())
                  for field in iterate(document.getTextFields())
                  if field.supportsService("com.sun.star.text.textfield.Annotation"))


class Events(unohelper.Base, XDocumentEventListener):
    """What Writer says happens to its documents."""

    def __init__(self):
        self.said = []

    def documentEventOccured(self, event):
        self.said.append(event.EventName)

    def disposing(self, source):
        pass


def main():
    sys.stdin.reconfigure(encoding="utf-8")
    request = json.loads(sys.stdin.read())
    folder = Path(request["folder"])
    said = {}

    def step(name, value):
        said[name] = value

    with office(request["soffice"], request["profile"]) as (desktop, context):
        def load(path):
            return desktop.loadComponentFromURL(path.as_uri(), "_blank", 0, (property_value("Hidden", True),))

        def save_as(document, path):
            document.storeAsURL(path.as_uri(), (property_value("FilterName", FILTERS[path.suffix]),))

        def command(document, name):
            document.getScriptProvider().getScript(
                f"vnd.sun.star.script:ibis.oxt|python|ibis.py${name}?language=Python&location=user:uno_packages",
            ).invoke((), (), ())

        events = Events()
        broadcaster = context.getValueByName("/singletons/com.sun.star.frame.theGlobalEventBroadcaster")
        broadcaster.addDocumentEventListener(events)
        for name, fixture in request["documents"].items():
            path = folder / f"{name}.docx"
            word_file(path, fixture)
            events.said.clear()
            document = load(path)
            step(f"{name} opened", holds(document))
            until = time.monotonic() + 60
            while "OnLayoutFinished" not in events.said and time.monotonic() < until:
                time.sleep(0.05)
            step(f"{name} opening", list(events.said))
            # Writer itself brings a field back from Undo without its code.
            whole = document.getText().createTextCursor()
            whole.gotoEndOfParagraph(True)
            whole.String = ""
            document.getUndoManager().undo()
            step(f"{name} undone", holds(document))
            document.getUndoManager().redo()
            document.getUndoManager().undo()
            document.getText().getEnd().setString(" Typed in Writer.")
            before = holds(document)
            document.store()
            step(f"{name} saved", word_fields(path))
            step(f"{name} kept", [before, holds(document)])
            save_as(document, folder / f"{name}.odt")
            document.close(True)

            document = load(folder / f"{name}.odt")
            step(f"{name} odt opened", holds(document))
            save_as(document, folder / f"{name} from odt.docx")
            step(f"{name} from odt", word_fields(folder / f"{name} from odt.docx"))
            step(f"{name} still open", holds(document))

            # Two side by side, the second a tracked insertion, in a hanging paragraph.
            text = document.getText()
            cursor = text.createTextCursorByRange(text.getEnd())
            for side in ("left", "right"):
                document.RecordChanges = side == "right"
                mark = document.createInstance("com.sun.star.text.ReferenceMark")
                mark.Name = f'{CITATION}{{"citationID":"{side}"}} RND{side}'
                cursor.String = f"({side})"
                text.insertTextContent(cursor, mark, True)
                cursor.collapseToEnd()
            # A person's own tracked changes within a citation stay theirs.
            cursor = text.createTextCursorByRange(document.getReferenceMarks().getByName(
                f'{CITATION}{{"citationID":"left"}} RNDleft').getAnchor().getStart())
            cursor.goRight(1, False)
            cursor.goRight(1, True)
            cursor.String = ""
            cursor.goRight(1, False)
            text.insertString(cursor, "!", False)
            document.RecordChanges = False
            sections = document.getTextSections()
            listed = text.createTextCursorByRange(sections.getByIndex(0).getAnchor())
            listed.ParaLeftMargin, listed.ParaFirstLineIndent = 1270, -1270
            before = holds(document)
            save_as(document, folder / f"{name} side.docx")
            step(f"{name} side by side", [before, holds(document)])
            step(f"{name} side by side file", word_fields(folder / f"{name} side.docx"))
            document.close(True)
            document = load(folder / f"{name} side.docx")
            listed = document.getTextSections().getByIndex(0).getAnchor()
            step(f"{name} hanging", [listed.ParaLeftMargin, listed.ParaFirstLineIndent])
            step(f"{name} tracked", document.getRedlines().hasElements())
            document.close(True)

            document = load(folder / f"{name}.odt")
            for suffix in (".rtf", ".doc"):
                save_as(document, folder / f"{name}{suffix}")
                document.close(True)
                document = load(folder / f"{name}{suffix}")
                step(f"{name} {suffix}", holds(document))
            document.close(True)

            # A bibliography over several pages, which Writer lays out in a part for each page.
            document = load(folder / f"{name}.odt")
            listed = document.getTextSections().getByIndex(0).getAnchor()
            cursor = listed.getText().createTextCursorByRange(listed.getStart())
            cursor.goRight(1, False)
            document.getUndoManager().enterUndoContext("Listed")  # Writer keeps a hundred steps.
            for index in range(100):
                listed.getText().insertString(cursor, f"nvented entry {index}.", False)
                listed.getText().insertControlCharacter(cursor, PARAGRAPH_BREAK, False)
            document.getUndoManager().leaveUndoContext()
            long = folder / f"{name} long.docx"
            told = [document.getCurrentController().PageCount, holds(document)]
            save_as(document, long)
            told.append(holds(document))
            document.store()
            step(f"{name} long", [*told, holds(document)])
            step(f"{name} long file", word_fields(long))
            if name.startswith("ibis-"):  # Ibis asks before it changes what Zotero wrote.
                told = [holds(document)]
                document.getCurrentController().PageCount  # Laid out again.
                command(document, "refresh")
                told += [holds(document), document.getCurrentController().PageCount]
                document.getUndoManager().undo()
                step(f"{name} long refreshed", [*told, holds(document)])
                document.store()
            document.close(True)

            # The window waits for all of a read or a change, and never longer: also when a
            # step fails, and when something else holds the window.
            if name == "ibis-notes":
                document = load(folder / f"{name}.odt")
                document.RecordChanges = True
                told, reading = [], []
                for held in (False, True):
                    if held:
                        document.lockControllers()
                    writer = Writer(document)

                    def fails(*_):
                        told.append([document.hasControllersLocked(), document.RecordChanges])
                        if len(told) % 3 == 2:
                            raise ValueError

                    def reads(fields=writer.each_field):
                        reading.append(document.hasControllersLocked())
                        return fields()

                    writer.write, writer.each_field = fails, reads
                    edits = [{**field, "expect": field["code"]} for field in writer.read()["fields"]]
                    with suppress(ValueError):
                        writer.apply(None, edits)
                    told.append([document.hasControllersLocked(), document.RecordChanges])
                document.unlockControllers()
                told.append([document.hasControllersLocked(), document.RecordChanges])
                # `ibis_build` is only in the add-on that Ibis built.
                sys.path.append(str(next((folder / "profile").rglob("ibis_build.py")).parent))
                from ibis_session import run as session
                writer, asked = Writer(document), []

                def looks(read=writer.read):
                    asked.append(document.hasControllersLocked())
                    return read()

                writer.read = looks
                _, failed = session(writer, "refresh", title="Refresh")
                step("waits", [told, all(reading), bool(asked) and all(asked), failed, document.hasControllersLocked()])
                document.close(True)

            # A save that writes the citations as plain text leaves the document to be saved again.
            if name == "ibis-notes":
                document = load(folder / f"{name}.odt")
                again = folder / f"{name} again.docx"
                document.getUndoManager().lock()  # Ibis puts the document back with Undo, so it does not begin.
                save_as(document, again)
                told = [document.isModified(), word_fields(again)["fields"]]
                document.getUndoManager().unlock()
                document.store()
                step("saved again", [*told, document.isModified(), word_fields(again)["fields"]])
                document.close(True)

            # What Ibis itself changes in a Word file goes back into it.
            document = load(path)
            command(document, "refresh")
            step(f"{name} refreshed", holds(document))
            document.store()
            step(f"{name} refreshed file", word_fields(path))
            document.close(True)

            # A Word field pasted into the document goes to ODT as a mark, and Undo keeps its steps.
            document = load(path)
            text = document.getText()
            text.insertString(text.getEnd(), " Typed.", False)
            manager = document.getUndoManager()
            manager.lock()
            for code, shown in (("", ""), (f'ADDIN {CITATION}{{"citationID":"pasted"}}', "(pasted)"), ("", "")):
                field = document.createInstance("com.sun.star.text.Fieldmark")
                text.insertTextContent(text.getEnd(), field, False)
                set_code(field, code)
                cursor = text.createTextCursorByRange(field.getAnchor().getEnd())
                cursor.goLeft(1, False)
                text.insertString(cursor, shown, False)
            manager.unlock()
            save_as(document, folder / f"{name} pasted.odt")
            step(f"{name} pasted", holds(document))
            save_as(document, folder / f"{name} pasted.docx")
            step(f"{name} other fields", [code for code, _ in fields_from_word(document)])
            manager.undo()
            step(f"{name} other fields again", [code for code, _ in fields_from_word(document)])
            manager.undo()
            step(f"{name} unpasted", document.getText().getString())
            document.close(True)

            # Redo lets a mark grow over the citation after it.
            document = load(folder / f"{name}.odt")
            text = document.getText()
            text.insertString(text.getEnd(), "(first) (second)", False)
            cursor = text.createTextCursorByRange(text.getEnd())
            for reach in (8, 16):
                cursor.gotoEnd(False)
                cursor.goLeft(reach, False)
                cursor.gotoEnd(True)
                mark = document.createInstance("com.sun.star.text.ReferenceMark")
                mark.Name = f'{CITATION}{{"citationID":"over{reach}"}} RNDover{reach}'
                text.insertTextContent(cursor, mark, True)
            save_as(document, folder / f"{name} grown.docx")
            step(f"{name} grown", word_fields(folder / f"{name} grown.docx"))
            document.close(True)

            # A link within a citation, and a citation whose deletion is tracked.
            document = load(folder / f"{name}.odt")
            text = document.getText()
            cursor = text.createTextCursorByRange(text.getEnd())
            cursor.String = "(see this link)"
            mark = document.createInstance("com.sun.star.text.ReferenceMark")
            mark.Name = f'{CITATION}{{"citationID":"linked"}} RNDlinked'
            text.insertTextContent(cursor, mark, True)
            cursor = text.createTextCursorByRange(mark.getAnchor().getEnd())
            cursor.goLeft(5, False)
            cursor.goLeft(4, True)
            cursor.HyperLinkURL = "https://example.org/invented"
            document.RecordChanges = True
            text.createTextCursorByRange(mark.getAnchor()).String = ""
            document.RecordChanges = False
            before = holds(document)
            save_as(document, folder / f"{name} linked.docx")
            step(f"{name} linked", [before, holds(document)])
            document.close(True)
            document = load(folder / f"{name} linked.docx")
            step(f"{name} linked opened", [holds(document), [
                portion.HyperLinkURL for portion in everything(document)
                if portion.TextPortionType == "Text" and portion.HyperLinkURL],
                document.getRedlines().hasElements()])
            document.close(True)

            # A supervisor's comments on a citation, on a claim with it, and at a point in it.
            document = load(folder / f"{name}.odt")
            text = document.getText()
            text.insertString(text.getEnd(), " as (seen here) shows", False)
            cursor = text.createTextCursorByRange(text.getEnd())
            cursor.goLeft(6, False)
            cursor.goLeft(11, True)
            mark = document.createInstance("com.sun.star.text.ReferenceMark")
            mark.Name = f'{CITATION}{{"citationID":"discussed"}} RNDdiscussed'
            text.insertTextContent(cursor, mark, True)
            for content, back, reach in (("Which edition?", 14, 4), ("This claim?", 21, 9), ("Page?", 9, 0)):
                cursor = text.createTextCursorByRange(text.getEnd())
                cursor.goLeft(back, False)
                cursor.goRight(reach, True)
                comment = document.createInstance("com.sun.star.text.textfield.Annotation")
                comment.Author, comment.Content = "Invented Supervisor", content
                text.insertTextContent(cursor, comment, bool(reach))
            path = folder / f"{name} comments.docx"
            told = [comments(document)]
            save_as(document, path)
            told.append(comments(document))
            document.close(True)
            for _ in range(2):
                document = load(path)
                told.append(comments(document))
                document.store()
                document.close(True)
            step(f"{name} comments", told)
            step(f"{name} comments file", word_fields(path))

            # A document whose citations the person took out has not lost any.
            document = load(path)
            for _, held in list(Writer(document).fields()):
                anchor = held.getAnchor()
                anchor.getText().createTextCursorByRange(anchor).setString("")
                if held.supportsService("com.sun.star.text.TextSection"):
                    held.dispose()
            save_as(document, folder / f"{name} emptied.docx")
            step(f"{name} emptied", word_fields(folder / f"{name} emptied.docx"))
            document.close(True)
    print(json.dumps(said))


if __name__ == "__main__":
    main()
