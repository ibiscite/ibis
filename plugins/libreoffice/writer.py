# SPDX-License-Identifier: MIT
"""Edit one Writer document through a private, headless UNO session."""

import json
from functools import cmp_to_key
from pathlib import Path
import secrets
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

import uno
from com.sun.star.beans import PropertyValue
from com.sun.star.beans.PropertyAttribute import REMOVABLE
from com.sun.star.connection import NoConnectException
from com.sun.star.document.MacroExecMode import NEVER_EXECUTE
from com.sun.star.document.UpdateDocMode import NO_UPDATE
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK


CITATION = "ZOTERO_ITEM CSL_CITATION "
BIBLIOGRAPHY = "ZOTERO_BIBL "
PREF = "ZOTERO_PREF_"
TEXT = "com.sun.star.text."


def property_value(name, value):
    prop = PropertyValue()
    prop.Name, prop.Value = name, value
    return prop


def entries(container):
    return (container.getByIndex(index) for index in range(container.getCount()))


class Writer:
    def __init__(self, document, at):
        self.document = document
        self.body = document.getText()
        self.at = at
        self.properties = document.getDocumentProperties().getUserDefinedProperties()
        self.record_changes = document.RecordChanges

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

    def pref_names(self):
        return [prop.Name for prop in self.properties.getPropertySetInfo().getProperties()
                if prop.Name.startswith(PREF) and prop.Name[len(PREF):].isdecimal()]

    def read(self):
        return {"properties": [[name, self.properties.getPropertyValue(name)] for name in self.pref_names()],
                "fields": [field for field, _ in self.fields()]}

    def placeholder(self, name, bibliography, footnote):
        self.document.RecordChanges = False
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
            raise ValueError("No body paragraph at the requested position.")
        cursor = self.body.createTextCursorByRange(paragraphs[self.at - 1 if self.at else -1].getEnd())
        name += " RND" + secrets.token_hex(5)
        if bibliography:
            self.body.insertControlCharacter(cursor, PARAGRAPH_BREAK, True)
            cursor.collapseToEnd()
        elif footnote:
            note = self.document.createInstance(TEXT + "Footnote")
            self.body.insertTextContent(cursor, note, False)
            cursor = note.createTextCursor()
        else:
            # A citation is spaced from the word or citation before it.
            before = self.body.createTextCursorByRange(cursor)
            before.goLeft(1, True)
            if before.String and not before.String.isspace() and before.String not in "([{“‘":
                self.body.insertString(cursor, " ", False)
                cursor.collapseToEnd()
        self.attach(cursor, name, bibliography)
        return next(field["id"] for field, _ in self.fields() if field["code"] == name)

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
            dispatch = self.document.createInstance("com.sun.star.frame.DispatchHelper")
            dispatch.executeDispatch(controller.getFrame(), ".uno:DeleteFields", "", 0,
                                     (property_value("TypeName", "SetRef"), property_value("NamePrefix", obj.Name)))
        else:
            if bibliography or not cursor.String:
                obj.dispose()
            self.write_text(cursor, edit["paragraphs"])
            if bibliography:
                hanging = edit.get("hanging_indent")
                cursor.ParaIsAutoFirstLineIndent = False
                cursor.ParaLeftMargin = 635 if hanging else 0  # A quarter inch in 1/100 mm.
                cursor.ParaFirstLineIndent = -635 if hanging else 0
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
        self.document.RecordChanges = False
        fields = {field["id"]: (field, obj) for field, obj in self.fields()}
        for edit in edits:
            field, obj = fields[edit["id"]]
            if field["code"] != edit["expect"]:
                raise ValueError("A Writer field changed before it could be saved.")
            self.write(obj, edit)
        if prefs is not None:
            for name in self.pref_names():
                self.properties.removeProperty(name)
            for name, value in prefs:
                self.properties.addProperty(name, REMOVABLE, value)
        self.document.RecordChanges = self.record_changes
        self.document.store()


def serve(request, desktop):
    document = desktop.loadComponentFromURL(request["url"], "_blank", 0, (
        property_value("Hidden", True), property_value("ReadOnly", request["readOnly"]),
        property_value("MacroExecutionMode", NEVER_EXECUTE), property_value("UpdateDocMode", NO_UPDATE),
    ))
    if document is None:
        raise ValueError("Writer could not open the document.")
    try:
        if not document.supportsService(TEXT + "TextDocument"):
            raise ValueError("The file is not a Writer text document.")
        if not request["readOnly"] and document.isReadonly():
            raise ValueError("Writer opened the document read-only. Close it in other apps and check permissions.")
        writer = Writer(document, request["at"])
        actions = {"read": writer.read, "placeholder": writer.placeholder, "save": writer.save}
        reply(result=None)
        for line in sys.stdin:
            args = json.loads(line)
            reply(result=actions[args.pop("action")](**args))
    finally:
        document.dispose()


def reply(**message):
    print(json.dumps(message), flush=True)


def stop(office, desktop):
    try:
        if desktop is not None and desktop.terminate():
            office.wait(timeout=20)
    except subprocess.TimeoutExpired:
        pass
    finally:
        if office.poll() is None:
            # The Windows launcher and soffice.bin both hold the private profile.
            if sys.platform == "win32":
                subprocess.run(["taskkill.exe", "/pid", str(office.pid), "/t", "/f"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            else:
                office.kill()
            office.wait()


def main():
    sys.stdin.reconfigure(encoding="utf-8")
    request = json.loads(sys.stdin.readline())
    pipe = "ibis_" + secrets.token_hex(16)
    context = uno.getComponentContext()
    resolver = context.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", context)
    with TemporaryDirectory(prefix="ibis-writer-") as profile:
        office = subprocess.Popen([
            request["soffice"], "-env:UserInstallation=" + Path(profile).as_uri(),
            "--headless", "--norestore", "--nodefault", "--nofirststartwizard",
            f"--accept=pipe,name={pipe};urp;StarOffice.ServiceManager",
        ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        desktop = None
        try:
            deadline = time.monotonic() + 60
            while True:
                try:
                    remote = resolver.resolve(f"uno:pipe,name={pipe};urp;StarOffice.ComponentContext")
                    break
                except NoConnectException:
                    if office.poll() is not None or time.monotonic() >= deadline:
                        raise ValueError("The private LibreOffice instance did not start.") from None
                    time.sleep(0.1)
            desktop = remote.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", remote)
            serve(request, desktop)
        finally:
            stop(office, desktop)


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        reply(error=str(error))
        sys.exit(1)
    except Exception as error:
        # UNO diagnostics can include document text and paths.
        reply(error=f"Writer automation failed ({type(error).__name__}).")
        sys.exit(1)
