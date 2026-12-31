# SPDX-License-Identifier: MIT
# The add-on's own commands on real documents in a private, headless Writer.
#   IBIS=/path/to/ibis node plugins/libreoffice/writer_live.test.mjs
# Append one or more unittest names, like WriterLiveTest.test_a_comment_on_a_citation_stays.
# WriterLiveTest.time_chicago times the 100th insertion and three updates.
# It needs no script provider: the menu runs here and drives Writer through UNO,
# with only its message boxes and dialogs replaced by what a person would see
# or answer.
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import types
import unittest
from unittest.mock import patch
from zipfile import ZipFile

sys.dont_write_bytecode = True
HERE = Path(__file__).parent
sys.path.insert(0, str(HERE))
from writer import office, property_value  # noqa: E402 (writer loads UNO)
from com.sun.star.uno import Exception as UnoException  # noqa: E402
from com.sun.star.text.ControlCharacter import PARAGRAPH_BREAK  # noqa: E402
from com.sun.star.text.TextContentAnchorType import AS_CHARACTER  # noqa: E402

IBIS = os.environ.get("IBIS")
SOFFICE = "/usr/bin/soffice"
FILTERS = {".docx": "MS Word 2007 XML", ".rtf": "Rich Text Format", ".odt": "writer8", ".doc": "MS Word 97"}


def reference(author, title, year):
    """What the picker sends for one invented book."""
    identity = "urn:ibis:" + hashlib.sha256(title.encode()).hexdigest()
    family, given = author.split(", ")
    return {"identity": identity, "item_data": json.dumps({
        "id": identity, "type": "book", "title": title, "publisher": "Imaginary Press",
        "author": [{"family": family, "given": given}], "issued": {"date-parts": [[year]]}})}


VALE = reference("Vale, Avery", "Lanterns of the North", 2024)
FEN = reference("Fen, Rowan", "Clouds over Hills", 2023)


def load_tests(loader, tests, pattern):
    """Give each group its own Writer and its own deadline. A direct run still gets every case."""
    group = os.environ.get("IBIS_WRITER_TEST_GROUP")
    if group is None:
        return tests
    cases = [case for suite in tests for case in suite]
    # As long as a whole group, so it gets one of its own.
    long = [case for case in cases if case.id().endswith(".test_damaged_citation_in_a_paper")]
    rest = [case for case in cases if case not in long]
    selected = {"1": rest[::4], "2": rest[1::4], "3": rest[2::4], "4": rest[3::4], "5": long}[group]
    if not selected:
        raise RuntimeError("Empty Writer test group")
    return unittest.TestSuite(selected)


@unittest.skipUnless(IBIS and Path(SOFFICE).exists(), "set IBIS, with LibreOffice installed")
class WriterLiveTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = cls.enterClassContext(TemporaryDirectory(prefix="ibis-writer-live-"))
        cls.folder = Path(folder)
        (cls.folder / "ibis").mkdir()
        (cls.folder / "ibis/.ibis-test-profile").touch(exist_ok=False)
        os.environ.update(IBIS_CONFIG_DIR=str(cls.folder / "ibis"), IBIS_TEST_PROFILE="1")
        # `setup` writes the add-on, words and all, and hands it to a program that ignores it.
        subprocess.run([IBIS, "libreoffice", "setup"], check=True, stdout=subprocess.DEVNULL,
                       env={**os.environ, "IBIS_LIBREOFFICE_PROGRAM": "/bin/true",
                            "IBIS_LIBREOFFICE_PROFILE": str(cls.folder / "office/user")})
        oxt = next((cls.folder / "ibis").rglob("ibis.oxt"))
        cls.requests = oxt.parent / "libreoffice"
        cls.requests.mkdir(mode=0o700, exist_ok=True)
        built = types.ModuleType("ibis_build")
        with ZipFile(oxt) as archive:
            exec(archive.read("python/pythonpath/ibis_build.py").decode(), built.__dict__)
        sys.modules["ibis_build"] = built
        cls.words = built.WORDS
        profile = (cls.folder / "office").as_uri()
        cls.desktop, cls.context = cls.enterClassContext(office(SOFFICE, profile))

        python = HERE / "extension" / "python"
        sys.path.insert(0, str(python))
        import ibis_files
        import ibis_session
        import ibis_writer
        cls.files, cls.session, cls.writer = ibis_files, ibis_session, ibis_writer
        # The add-on runs inside Writer. Out here, news of a closing window can block Writer for good: it
        # hands the window over while it waits for this process to drop an Undo step. The tests bring the news.
        ibis_session.Window.listen = lambda _: None
        cls.menu = types.ModuleType("ibis_menu")
        cls.menu.XSCRIPTCONTEXT = types.SimpleNamespace(
            getComponentContext=lambda: cls.context, getDocument=lambda: cls.document, getDesktop=lambda: cls.desktop)
        exec(compile((python / "ibis.py").read_text("utf-8"), "ibis.py", "exec"), cls.menu.__dict__)
        cls.serial = 0

    def setUp(self):
        self.said, self.yes = [], False

        def message_box(_context, _document, text, question=False):
            self.said.append(text)
            return self.menu.YES if question and self.yes else None

        self.menu.message_box = self.files.message_box = message_box
        self.open("private:factory/swriter")

    def tearDown(self):
        self.document.setModified(False)
        self.document.close(True)

    def open(self, url):
        type(self).document = self.desktop.loadComponentFromURL(url, "_blank", 0, ())
        self.body = self.document.getText()
        # As the add-on does for each window that opens.
        self.session.watch_front(self.context, self.document)
        if self.session.front:
            # The news that it is in front can come late, and would hold a citation back.
            self.in_front(self.document)

    def save_as(self, name):
        path = self.folder / name
        self.document.storeAsURL(path.as_uri(), (property_value("FilterName", FILTERS[path.suffix]),))
        return path

    def view(self):
        return self.document.getCurrentController().getViewCursor()

    def type(self, text):
        self.body.insertString(self.body.getEnd(), text, False)
        self.view().gotoRange(self.body.getEnd(), False)

    def cite(self, *references, style="apa", pressed=None, opened=None, windows=0, corrected=None, opening=None):
        type(self).serial += 1
        token = str(self.serial).zfill(32)
        request = self.requests / f"{token}.json"
        request.touch(mode=0o600)
        request.write_text(json.dumps({"token": token, "until_ms": int(time.time() * 1000) + 4900, "citation": {
            "style": style, "references": references}, **({"corrected": corrected} if corrected else {})}))
        pressed = pressed or self.session.now()
        args = token, str(pressed), str(opened or pressed), str(windows)
        said = self.command("insert_for", *args, opening) if opening else self.command("insert", *args)
        # Unclaimed, the request is still there and the picker takes it back. Claimed, Writer's answer lies in its place,
        # a moment after the add-on has closed the Undo step.
        until = time.time() + 5
        while not request.exists() and time.time() < until:
            time.sleep(0.02)
        left = json.loads(request.read_text("utf-8")) if request.exists() else None
        self.waits = isinstance(left, dict) and "citation" in left
        self.answer = None if self.waits else left
        return said

    def in_front(self, document):
        """A person clicks into this document's window."""
        type(self).document = document
        frame = document.getCurrentController().getFrame()
        frame.activate()
        clicked, until = time.time(), time.time() + 10
        while self.session.front.document != document.RuntimeUID and time.time() < until:
            time.sleep(0.02)
            if time.time() - clicked > 1:
                # A window that opened a moment ago took the focus back, or its news came last. A window that
                # has the focus already sends none, so click into another one first.
                for other in self.desktop.getFrames():
                    if other != frame:
                        other.getContainerWindow().setFocus()
                        time.sleep(0.1)
                frame.getContainerWindow().setFocus()
                clicked = time.time()
        self.assertEqual(self.session.front.document, document.RuntimeUID)

    def second(self):
        """Another document without a file name, open until the test ends."""
        document = self.desktop.loadComponentFromURL("private:factory/swriter", "_blank", 0, ())
        self.addCleanup(lambda: (document.setModified(False), document.close(True)))
        return document

    def command(self, name, *args):
        """Runs one command of the Ibis menu; what it said."""
        self.said.clear()
        raised = None  # unittest cannot show an error of UNO's.
        try:
            getattr(self.menu, name)(*args)
        except UnoException as error:
            raised = f"{name} raised {type(error).__name__}: {error.Message}"
        if raised:
            self.fail(raised)
        return list(self.said)

    def restyle(self, style=None, language=None, **checks):
        def window(styles, languages, selected):
            self.preferences = {**selected, "style": styles[selected["style"]],
                                "language": languages[selected["language"]]}
            if style is not None:
                selected["style"] = styles.index(style)
            if language is not None:
                selected["language"] = languages.index(language)
            return {**selected, **checks}

        with patch.object(self.menu, "dialog", window):
            return self.command("restyle")

    def dispatch(self, command, **options):
        self.context.ServiceManager.createInstanceWithContext(
            "com.sun.star.frame.DispatchHelper", self.context).executeDispatch(
                self.document.getCurrentController().getFrame(), command, "", 0,
                tuple(property_value(name, value) for name, value in options.items()))

    def mark(self, index=0):
        """A citation by its place in the text: Writer lists them by name, which is random."""
        placed = [portion.ReferenceMark for portion in self.writer.everything(self.document)
                  if portion.TextPortionType == "ReferenceMark" and portion.IsStart]
        return placed[index].getAnchor()

    def within(self, anchor, start, length=0):
        cursor = anchor.getText().createTextCursorByRange(anchor.getStart())
        cursor.goRight(start, False)
        cursor.goRight(length, True)
        return cursor

    def listed(self):
        return self.document.getTextSections().getByIndex(0).getAnchor().getString()

    def caption(self, text):
        """A caption's frame that ends in a citation, as a Word file or a paste brings one."""
        frame = self.document.createInstance("com.sun.star.text.TextFrame")
        self.body.insertTextContent(self.body.getEnd(), frame, False)
        frame.setString(text)
        name = self.document.getReferenceMarks().getByIndex(0).Name
        cursor = frame.createTextCursorByRange(frame.getEnd())
        cursor.setString("(Vale, 2024)")
        self.writer.Writer(self.document).attach(cursor, name[:-10] + "0123456789", False)
        self.view().gotoRange(self.body.getEnd(), False)

    def comments(self):
        return [field.Content for field in self.writer.iterate(self.document.getTextFields())
                if field.supportsService("com.sun.star.text.textfield.Annotation")]

    def comment(self, cursor, content):
        comment = self.document.createInstance("com.sun.star.text.textfield.Annotation")
        comment.Author, comment.Content = "Invented Supervisor", content
        cursor.getText().insertTextContent(cursor, comment, True)

    def shown(self):
        """The body's text, with what is marked as deleted in brackets."""
        out, deleted = "", False
        for portion in self.writer.everything(self.document):
            if portion.TextPortionType == "Redline" and portion.RedlineType == "Delete":
                deleted = portion.IsStart
                out += "[" if deleted else "]"
            out += portion.String
        return out

    # The document in front at Return, and a switch before Writer takes the citation.

    def test_a_citation_never_goes_into_a_document_that_came_to_the_front_later(self):
        self.command("insert")  # As when the picker opens.
        first, second = self.document, self.second()
        try:
            self.in_front(second)
            self.in_front(first)
            pressed = self.session.now()
            time.sleep(0.02)
            self.in_front(second)
            self.assertEqual(self.cite(VALE, pressed=pressed), [])
            self.assertTrue(self.waits)
            self.assertEqual([first.getText().getString(), second.getText().getString()], ["", ""])
            # Back in the first one, Try Again puts it there, once.
            self.in_front(first)
            time.sleep(0.02)
            self.cite(VALE)
            self.assertEqual(self.answer, "Arrived")
            self.assertEqual([first.getText().getString(), second.getText().getString()], ["(Vale, 2024)", ""])
        finally:
            type(self).document = first

    def test_a_picker_opened_over_a_document_closed_since_cites_in_no_other(self):
        first = self.document
        self.open("private:factory/swriter")
        second = self.document
        self.command("insert")
        self.in_front(first)
        opened = self.session.now()
        time.sleep(0.02)
        self.in_front(second)
        first.close(True)
        time.sleep(0.02)
        self.cite(VALE, opened=opened)
        self.assertTrue(self.waits)
        self.assertEqual(second.getText().getString(), "")
        self.cite(VALE)
        self.assertEqual(second.getText().getString(), "(Vale, 2024)", "a picker opened over this one")

    def test_the_same_document_back_in_front_is_no_change(self):
        self.command("insert")
        self.in_front(self.document)
        pressed = self.session.now()
        time.sleep(0.02)
        self.document.getCurrentController().getFrame().activate()  # The picker closed.
        self.cite(VALE, pressed=pressed)
        helper = self.session.idle[0][1]
        self.assertEqual(self.command("refresh"), [])
        self.assertIs(self.session.idle[0][1], helper)
        self.assertEqual(self.body.getString(), "(Vale, 2024)")

    def test_an_add_on_that_was_not_loaded_yet_guesses_no_document(self):
        self.session.front = None
        first, second = self.document, self.second()
        pressed = self.session.now()
        self.command("insert")  # What the picker's opening sent comes late as well.
        self.cite(VALE, pressed=pressed)
        self.assertTrue(self.waits, "either one can have been in front")
        self.assertEqual([first.getText().getString(), second.getText().getString()], ["", ""])
        self.in_front(first)
        time.sleep(0.02)
        self.cite(VALE)
        self.assertEqual(self.answer, "Arrived", "Try Again")

    def test_an_add_on_that_was_not_loaded_yet_takes_the_only_document_at_the_second_return(self):
        for windows in (0, 1):
            self.session.front = None
            self.body.setString("")
            pressed = self.session.now()
            time.sleep(0.02)
            # Nobody saw where the cursor stood, and the person may have typed on.
            self.assertTrue(self.cite(VALE, windows=windows, pressed=pressed))
            self.assertEqual(self.body.getString(), "")
            time.sleep(0.02)
            self.cite(VALE, windows=windows)
            self.assertEqual(self.body.getString(), "(Vale, 2024)", windows)

    # The picker leaves at Return, and what is typed until Writer has the citation goes into the document.

    def opens(self):
        """The picker takes the keyboard. The time of Return."""
        window = next(window for window in self.session.front.windows if window.uid == self.document.RuntimeUID)
        window.windowDeactivated(None)
        time.sleep(0.02)
        pressed = self.session.now()
        time.sleep(0.02)
        window.windowActivated(None)
        return pressed

    def test_words_typed_after_return_follow_the_citation_and_the_cursor_stays_after_them(self):
        for before, after in (("Claim ", "."), ("", ""), ("One\rTwo ", " end"), ("One\r", "Two")):
            for style in ("apa", "chicago-notes-bibliography"):
                with self.subTest(before=before, after=after, style=style):
                    self.body.setString("")
                    self.body.insertString(self.body.getEnd(), before.replace("\r", "\n") + after, False)
                    self.view().gotoEnd(False)
                    if after:
                        self.view().goLeft(len(after), False)
                    pressed = self.opens()
                    self.view().getText().insertString(self.view(), " typed", False)
                    self.assertEqual(self.cite(VALE, pressed=pressed, style=style), [])
                    self.assertEqual(self.answer, "Arrived")
                    text = self.body.getString().replace("\r\n", "\n")
                    start = before.replace("\r", "\n")
                    self.assertTrue(text.startswith(start) and text.endswith(" typed" + after), text)
                    self.assertGreater(len(text), len(start + " typed" + after))
                    self.view().getText().insertString(self.view(), " on", False)
                    self.assertTrue(self.body.getString().endswith(" typed on" + after))

    def test_a_new_line_after_return_leaves_the_citation_on_the_old_one(self):
        self.type("Claim ")
        pressed = self.opens()
        self.type("\r")
        self.type("Next")
        self.cite(VALE, pressed=pressed)
        self.assertEqual(self.body.getString().replace("\r\n", "\n"), "Claim (Vale, 2024)\nNext")

    def test_a_click_elsewhere_after_return_does_not_take_the_citation_along(self):
        self.type("Claim . Other words.")
        self.view().gotoRange(self.within(self.body, 6), False)
        pressed = self.opens()
        self.view().gotoEnd(False)
        self.cite(VALE, pressed=pressed)
        self.assertEqual(self.body.getString(), "Claim (Vale, 2024). Other words.")

    def test_a_place_whose_paragraph_was_deleted_is_refused(self):
        for text, place, start, count, left in (
            ("One.\n\nThree.", 5, 4, 1, "One.\nThree."),
            ("One.\nTwo.\nThree.", 5, 5, 5, "One.\nThree."),
            ("One.\nTwo.", 0, 0, 5, "Two."),
        ):
            with self.subTest(text=text, place=place):
                self.body.setString(text)
                self.view().gotoRange(self.within(self.body, place), False)
                pressed = self.opens()
                self.within(self.body, start, count).String = ""
                self.assertTrue(self.cite(VALE, pressed=pressed))
                self.assertEqual(self.body.getString().replace("\r\n", "\n"), left)

    def test_late_news_of_the_lost_keyboard_is_refused(self):
        self.type("Claim")
        window = next(window for window in self.session.front.windows if window.uid == self.document.RuntimeUID)
        window.windowActivated(None)
        time.sleep(0.02)
        pressed = self.session.now()
        time.sleep(0.02)
        window.windowDeactivated(None)
        window.windowActivated(None)
        self.type(" typed")
        self.assertTrue(self.cite(VALE, pressed=pressed))
        self.assertEqual(self.body.getString(), "Claim typed")

    def test_the_picker_gets_the_citation_back_when_its_place_has_changed(self):
        self.type("Claim ")
        pressed = self.opens()
        self.body.setString("Other")
        self.assertTrue(self.cite(VALE, pressed=pressed))
        self.assertNotEqual(self.answer, "Arrived")
        self.assertEqual(self.body.getString(), "Other")

    def test_a_window_that_is_no_text_document_is_no_reason_to_refuse(self):
        window = self.desktop.findFrame("_blank", 0)
        self.addCleanup(lambda: window.close(True))
        self.session.front = None
        pressed = self.session.now()
        time.sleep(0.02)
        # Ibis learns late which document is in front, but knows this window.
        self.session.watch_front(self.context, self.document).windows[0].started = pressed
        self.cite(VALE, windows=2, pressed=pressed)
        self.assertEqual(self.body.getString(), "(Vale, 2024)")

    def test_the_only_document_left_does_not_stand_for_the_one_that_was_closed(self):
        self.session.front = None
        self.cite(VALE, windows=2)  # The document in front at Return is closed since.
        self.assertTrue(self.waits)
        self.assertEqual(self.body.getString(), "")
        time.sleep(0.02)
        self.cite(VALE, windows=1)
        self.assertEqual(self.answer, "Arrived", "Try Again")
        self.assertEqual(self.body.getString(), "(Vale, 2024)")

    # A citation in a caption's frame or a header.

    def test_a_citation_in_a_caption_leaves_refresh_working(self):
        self.type("Claim.")
        self.cite(VALE)
        self.caption("Figure 1. Source: ")
        self.assertEqual(self.command("refresh"), [])

    def test_a_citation_in_a_caption_does_not_cost_the_word_file_the_others(self):
        self.type("Claim.")
        self.cite(VALE)
        self.caption("Figure 1. Source: ")
        path = self.save_as("caption.docx")
        self.files.saving(self.context, self.document)  # As the jobs of Jobs.xcu do at Ctrl+S.
        self.document.store()
        self.files.saved(self.context, self.document)
        self.assertGreater(ZipFile(path).read("word/document.xml").count(b"ZOTERO_ITEM"), 0, self.said)
        # Opened again, the caption's frame is a shape with a text.
        self.document.close(True)
        self.open(path.as_uri())
        self.files.shown(self.context, self.document)
        self.assertEqual(len(self.names()), 2)
        self.assertEqual(self.restyle("MLA"), [])
        caption, = self.writer.boxes(self.document.getDrawPage())
        self.assertEqual(caption.getString(), "Figure 1. Source: (Vale)")

    # A command with the cursor in a field.

    def test_the_heading_ibis_wrote_follows_its_list(self):
        for own in (None, "Sources"):
            with self.subTest(own=own):
                self.body.setString("")
                self.type("Claim.")
                self.cite(VALE)
                self.assertEqual(self.restyle("APA"), [])
                self.command("add_bibliography")
                self.assertIn("\nReferences\n", self.body.getString())
                if own:
                    text = self.document.createSearchDescriptor()
                    text.SearchString = "References"
                    self.document.findFirst(text).setString(own)
                self.assertEqual(self.restyle("MLA"), [])
                self.assertIn("\n%s\n" % (own or "Works Cited"), self.body.getString())

    def test_a_second_bibliography_leaves_the_first_alive(self):
        self.type("Claim.")
        self.cite(VALE)
        self.command("add_bibliography")
        before = self.body.getString()
        self.assertTrue(self.command("add_bibliography"))
        self.assertEqual(self.body.getString(), before)
        self.view().gotoRange(self.body.getStart(), False)
        self.assertEqual(self.cite(FEN), [])
        self.assertIn("Clouds over Hills", self.listed())

    def test_citing_with_the_cursor_in_a_citation_keeps_that_citation_whole(self):
        for place in (1, 5, 7):  # After the bracket, in a word and after a space.
            with self.subTest(place=place):
                self.body.setString("")
                self.type("Claim.")
                self.cite(VALE)
                self.view().gotoRange(self.within(self.mark(), place), False)
                self.cite(FEN)
                self.assertEqual(self.body.getString(), "Claim. (Vale, 2024) (Fen, 2023)")

    def test_citing_right_after_a_moved_citation(self):
        self.type("Claim. ")
        self.cite(VALE)
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Cut")
        self.dispatch(".uno:Paste")
        self.assertEqual(self.cite(FEN), [])
        self.assertEqual(self.body.getString(), "Claim. (Vale, 2024) (Fen, 2023)")

    def test_words_typed_after_a_moved_citation_are_not_part_of_it(self):
        self.type("Claim. ")
        self.cite(VALE)
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Cut")
        self.dispatch(".uno:Paste")
        self.dispatch(".uno:InsertText", Text=" as shown.")
        self.assertEqual(self.restyle("MLA"), [])
        self.assertEqual(self.body.getString(), "Claim. (Vale) as shown.")

    # A document under review.

    def test_a_citation_marked_as_deleted_stays_deleted(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" as shown.")
        self.document.RecordChanges = True
        self.body.createTextCursorByRange(self.mark()).setString("")
        self.assertEqual(self.shown(), "Claim. [(Vale, 2024)] as shown.")
        self.assertEqual(self.restyle("MLA"), [self.words["kept-held-revision"]])
        self.assertEqual(self.shown(), "Claim. [(Vale, 2024)] as shown.")
        manager = self.document.getUndoManager()
        manager.undo()
        manager.redo()
        self.assertEqual(self.shown(), "Claim. [(Vale, 2024)] as shown.")
        self.dispatch(".uno:AcceptAllTrackedChanges")
        self.assertEqual(self.document.getReferenceMarks().Count, 0)

    def test_a_comment_on_a_citation_stays(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" as shown.")
        self.comment(self.within(self.mark(), 1, 4), "Which edition?")
        self.cite(FEN)
        both = self.within(self.mark(), 1, 4)
        both.gotoRange(self.body.getEnd(), True)
        both.goLeft(3, True)
        self.comment(both, "Say this once.")
        self.assertEqual(self.restyle("MLA"), [])
        self.assertEqual(self.body.getString(), "Claim. (Vale) as shown. (Fen)")
        self.assertEqual(sorted(self.comments()), ["Say this once.", "Which edition?"])

    def test_a_comment_on_a_bibliography_entry_stays(self):
        self.type("Claim.")
        self.cite(VALE)
        self.command("add_bibliography")
        self.comment(self.within(self.document.getTextSections().getByIndex(0).getAnchor(), 0, 4), "Wrong year?")
        self.view().gotoRange(self.body.getStart(), False)
        self.assertEqual(self.cite(FEN), [])
        self.assertEqual(self.comments(), ["Wrong year?"])

    # What the person is told.

    def test_a_bibliography_kept_as_edited_is_named(self):
        self.type("Claim.")
        self.cite(VALE)
        self.command("add_bibliography")
        self.within(self.document.getTextSections().getByIndex(0).getAnchor(), 4).setString("!")
        self.view().gotoRange(self.body.getStart(), False)
        told = self.cite(FEN) + self.command("refresh")
        self.assertNotIn("Clouds over Hills", self.listed())
        self.assertEqual(told, [self.words["kept-edited"], self.words["restore-edited"]])
        self.yes = True
        self.assertEqual(self.command("refresh"), [self.words["restore-edited"]])
        self.assertIn("Clouds over Hills", self.listed())
        self.assertNotIn("!", self.listed())
        self.assertEqual(self.command("refresh"), [])

    def test_saving_an_old_word_file_says_its_citations_are_plain_text(self):
        self.type("Claim.")
        path = self.save_as("old.doc")
        self.document.close(True)
        self.open(path.as_uri())
        self.view().gotoRange(self.body.getEnd(), False)
        self.assertEqual(self.cite(VALE), [])
        self.said.clear()
        self.files.saving(self.context, self.document)  # As the jobs of Jobs.xcu do at Ctrl+S.
        self.document.store()
        self.files.saved(self.context, self.document)
        self.assertEqual(self.said, [self.words["format-plain"]])

    def test_citation_language_changes_the_paper_and_one_undo_brings_it_back(self):
        book = json.loads(VALE["item_data"])
        del book["issued"]
        self.type("Claim.")
        self.cite({**VALE, "item_data": json.dumps(book)})
        self.command("add_bibliography")
        self.assertIn("n.d.", self.mark().getString())
        self.assertIn("n.d.", self.listed())
        before = self.writer.Writer(self.document).read()
        self.assertEqual(self.restyle(language="German (Germany)"), [])
        self.assertEqual(self.preferences, {"style": "APA", "language": "",
                                            "include_url": False, "journal_abbreviations": True, "delay_updates": False})
        for text in (self.mark().getString(), self.listed()):
            self.assertIn("o. J.", " ".join(text.split()))
        self.assertEqual(self.restyle(), [])
        self.assertEqual(self.preferences["language"], "German (Germany)")
        self.document.getUndoManager().undo()
        self.assertEqual(self.writer.Writer(self.document).read(), before)

    def test_journal_choices_change_the_list_and_keep_zoteros_other_preferences(self):
        article = {**json.loads(FEN["item_data"]), "type": "article-journal", "page": "1-9",
                   "container-title": "Journal of Imaginary Weather", "container-title-short": "J Imag Weather",
                   "URL": "https://example.org/clouds"}
        self.type("Claim.")
        self.cite({**FEN, "item_data": json.dumps(article)})
        self.command("add_bibliography")
        writer = self.writer.Writer(self.document)
        other = """<pref value='A &amp; B'  name="unfamiliar"></pref>"""

        def prefs():
            return "".join(value for _, value in self.writer.read_prefs(writer.properties))

        xml = prefs().replace("</prefs>", other + "</prefs>")
        self.writer.set_prefs(writer.properties, [["ZOTERO_PREF_1", xml]])
        self.assertNotIn(article["URL"], self.listed())
        self.assertEqual(self.restyle(include_url=True), [])
        self.assertIn(article["URL"], self.listed())
        self.assertIn(article["container-title"], self.listed())
        self.assertEqual(self.restyle(journal_abbreviations=False), [])
        self.assertTrue(self.preferences["include_url"])
        self.assertTrue(self.preferences["journal_abbreviations"])
        # APA prints whole journal names, whatever the choice.
        self.assertIn(article["container-title"], self.listed())
        self.assertIn(article["URL"], self.listed())
        self.assertIn(other, prefs())
        self.assertEqual(self.restyle(include_url=False, journal_abbreviations=True), [])
        self.assertFalse(self.preferences["journal_abbreviations"])
        # Each change has its own mark. Everything else is as it was.
        step = re.compile('<pref name="ibisStep" value="[^"]*"/>')
        self.assertEqual(step.sub("", prefs()), step.sub("", xml))

    def numbered_list(self):
        self.type("First.")
        self.cite(VALE, style="ieee")
        self.type(" Second.")
        self.cite(FEN)
        self.type(" My last words.")
        self.command("add_bibliography")

    def reopen(self, path):
        self.document.close(True)
        self.open(path.as_uri())
        self.files.shown(self.context, self.document)

    def test_save_never_redirects_a_plain_copy(self):
        self.numbered_list()
        path = self.save_as("copy.odt")
        self.reopen(path)
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Copy")
        self.view().gotoRange(self.within(self.body, self.body.String.index("My last")), False)
        self.dispatch(".uno:Paste")
        self.assertEqual(len(self.names()), 2)
        self.body.createTextCursorByRange(self.mark()).String = ""
        before = self.body.String
        self.assertIn("[1]My last", before)
        self.said.clear()
        self.save()
        self.save()
        self.assertEqual(self.body.String, before)
        self.assertEqual(self.said, [self.words["copied"]])
        self.reopen(path)
        self.save()
        self.assertEqual(self.body.String, before)

    def test_save_retries_a_missed_refresh_after_reopening(self):
        self.numbered_list()
        path = self.save_as("retry.odt")
        self.body.createTextCursorByRange(self.mark()).String = ""
        self.said.clear()
        with patch.object(self.session, "ibis_command", return_value=None):
            self.save()
            self.save()
        self.assertEqual(self.mark().String, "[2]")
        self.reopen(path)
        self.within(self.body, 0).String = "Typed. "
        self.save()
        self.assertEqual(self.mark().String, "[1]")
        self.assertNotIn("Lanterns", self.listed())
        self.assertIn("Typed.", self.body.String)
        self.assertEqual(self.said, [self.words["save-stale"]])
        with patch.object(self.session, "save_plan") as plan:
            self.save()
            plan.assert_not_called()

    def test_first_save_rechecks_a_list_converted_from_word(self):
        self.numbered_list()
        path = self.save_as("retry.docx")
        self.body.createTextCursorByRange(self.mark()).String = ""
        # Only the list refresh failed. The Word conversion still succeeded.
        plan = self.session.save_plan
        with patch.object(self.session, "save_plan",
                          side_effect=lambda doc, cmd: None if cmd == "save" else plan(doc, cmd)):
            self.assertIsNone(self.save())
        self.reopen(path)
        self.assertEqual(self.mark().String, "[2]")
        self.within(self.body, 0).String = "New text. "
        self.assertIsNone(self.save())
        self.assertEqual(self.mark().String, "[1]")
        self.assertNotIn("Lanterns", self.listed())

    def test_save_rechecks_ibid_when_a_note_intervenes(self):
        # Modern Chicago uses short titles. This note style makes the adjacency visible.
        xml = ('<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="note">'
               '<info><title>Note adjacency</title><id>urn:example:adjacent</id></info>'
               '<citation><layout><choose><if position="ibid" match="any">'
               '<text term="ibid" text-case="capitalize-first"/></if>'
               '<else><text variable="title"/></else></choose></layout></citation>'
               '<bibliography><layout><text variable="title"/></layout></bibliography></style>')
        styles = self.folder / "ibis" / "styles"
        styles.mkdir(exist_ok=True)
        file = styles / ("custom-" + hashlib.sha256(xml.encode()).hexdigest()[:32] + ".csl")
        file.write_text(xml)
        self.addCleanup(file.unlink)
        self.type("First.")
        self.cite(VALE)
        self.type(" Again.")
        self.cite(VALE)
        self.type(" End.")
        self.command("add_bibliography")
        self.assertEqual(self.restyle("Note adjacency"), [])
        notes = self.document.Footnotes
        self.assertIn("Ibid.", notes.getByIndex(1).String)
        self.save_as("adjacent.odt")
        note = self.document.createInstance("com.sun.star.text.Footnote")
        self.body.insertTextContent(self.within(self.body, self.body.String.index("Again")), note, False)
        note.String = "An intervening remark."
        self.save()
        self.assertEqual(notes.getByIndex(1).String, "An intervening remark.")
        self.assertIn("Lanterns", notes.getByIndex(2).String)

    def test_save_defers_a_pending_deletion_or_hidden_citation(self):
        for kind in ("deleted", "hidden"):
            with self.subTest(kind=kind):
                self.tearDown()
                self.setUp()
                self.numbered_list()
                self.save_as(kind + ".odt")
                second = self.body.createTextCursorByRange(self.mark(1))
                if kind == "hidden":
                    second.CharHidden = True
                else:
                    self.document.RecordChanges = True
                    second.String = ""
                    self.document.RecordChanges = False
                    self.document.ShowChanges = False
                self.body.createTextCursorByRange(self.mark()).String = ""
                before = self.body.String
                undo = self.document.UndoManager.AllUndoActionTitles
                self.said.clear()
                self.save()
                self.save()
                self.assertEqual(self.body.String, before)
                self.assertEqual(self.document.UndoManager.AllUndoActionTitles, undo)
                self.assertEqual(self.said, [self.words["save-hidden"]])

    def test_save_after_a_deletion_updates_only_the_live_list_and_numbers_as_one_undo(self):
        self.numbered_list()
        self.save_as("numbers.odt")
        self.body.createTextCursorByRange(self.mark()).setString("")
        before = self.body.getString()
        self.assertIn("[2]", before)
        self.files.saving(self.context, self.document)
        self.assertEqual(self.mark().getString(), "[1]")
        self.assertIn("My last words.", self.body.getString())
        self.assertNotIn("Lanterns", self.listed())
        self.assertIn("Clouds", self.listed())
        undo = self.document.getUndoManager()
        self.assertEqual(undo.getCurrentUndoActionTitle(), self.words["step-refresh"])
        undo.undo()
        self.assertEqual(self.body.getString(), before)
        undo.redo()
        self.assertNotIn("Lanterns", self.listed())
        undo.undo()
        undo.undo()
        self.body.createTextCursorByRange(self.mark(1)).setString("")
        self.files.saving(self.context, self.document)
        self.assertIn("Lanterns", self.listed())
        self.assertNotIn("Clouds", self.listed())

    def check_moved_paper(self, path):
        self.save()
        self.assertEqual(self.document.getUndoManager().getCurrentUndoActionTitle(), self.words["step-refresh"])
        self.document.close(True)
        self.open(path.as_uri())
        self.files.shown(self.context, self.document)
        self.assertEqual([self.mark(i).getString() for i in range(2)], ["[1]", "[2]"])
        codes = self.names_in_order()
        self.assertIn("Clouds", codes[0])
        self.assertIn("Lanterns", codes[1])
        self.assertLess(self.listed().index("Clouds"), self.listed().index("Lanterns"))
        self.assertIn("My last words.", self.body.getString())

    def names_in_order(self):
        return [field["code"] for field in self.writer.Writer(self.document).read()["fields"]
                if field["code"].startswith(self.writer.CITATION)]

    def test_save_after_cut_save_paste_and_undo(self):
        self.numbered_list()
        path = self.save_as("cut.odt")
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Cut")
        self.save()
        self.assertNotIn("Lanterns", self.listed())
        self.view().gotoRange(self.within(self.body, self.body.String.index("My last")), False)
        self.dispatch(".uno:Paste")
        undo = self.document.getUndoManager()
        undo.undo()
        self.assertEqual(self.document.getReferenceMarks().Count, 1)
        undo.redo()
        self.check_moved_paper(path)

    def test_save_after_dragging_a_citation_before_another(self):
        self.numbered_list()
        path = self.save_as("moved.odt")
        # Move Writer's selection by its transferable, without a trip through the clipboard.
        controller = self.document.getCurrentController()
        self.view().gotoRange(self.mark(1), False)
        selection = controller.getTransferable()
        self.body.createTextCursorByRange(self.mark(1)).setString("")
        self.view().gotoRange(self.body.getStart(), False)
        controller.insertTransferable(selection)
        self.check_moved_paper(path)

    def test_a_foreign_mark_waits_for_explicit_update(self):
        self.numbered_list()
        self.save_as("foreign.odt")
        foreign = self.names_in_order()[0][:-10] + "0123456789"
        self.body.createTextCursorByRange(self.mark()).setString("")
        self.save()
        cursor = self.body.createTextCursor()
        cursor.setString("[1]")
        self.writer.Writer(self.document).attach(cursor, foreign, False)
        before = self.body.String
        with patch.object(self.session, "save_plan") as plan:
            self.save()
            plan.assert_not_called()
        self.assertEqual(self.body.String, before)
        self.assertNotIn("Lanterns", self.listed())

    def silent_helper(self):
        silent = self.folder / "slow-save"
        silent.write_text("#!/usr/bin/python3\nimport time\ntime.sleep(5)\n")
        silent.chmod(0o755)
        return str(silent)

    def test_save_does_not_wait_for_a_missing_or_silent_ibis(self):
        self.numbered_list()
        path = self.save_as("silent.odt")
        self.body.createTextCursorByRange(self.mark()).setString("")
        for command in (None, self.silent_helper()):
            with self.subTest(command=command), patch.object(self.session, "ibis_command", return_value=command):
                self.type(" Kept.")
                before = self.body.String
                start = time.monotonic()
                self.save()
                self.assertLess(time.monotonic() - start, 2)
                self.assertFalse(self.document.isModified())
                self.assertEqual(self.body.String, before)
                self.assertEqual(self.mark().String, "[2]")
        self.document.close(True)
        self.open(path.as_uri())
        self.assertEqual(self.body.String, before)

    def test_save_skips_delayed_updates_and_an_edited_list(self):
        self.numbered_list()
        self.restyle(delay_updates=True)
        self.save_as("delayed.odt")
        self.body.createTextCursorByRange(self.mark()).setString("")
        unchanged = self.body.getString()
        self.said.clear()
        self.save()
        self.assertEqual(self.said, [])
        self.assertEqual(self.body.getString(), unchanged)
        self.document.getUndoManager().undo()
        self.restyle(delay_updates=False)
        self.body.createTextCursorByRange(self.mark()).setString("")
        self.within(self.document.getTextSections().getByIndex(0).getAnchor(), 4).setString("!")
        unchanged = self.body.getString()
        self.said.clear()
        self.save()
        self.assertEqual(self.said, [self.words["save-stale"]])
        self.assertEqual(self.body.getString(), unchanged)

    def test_save_leaves_citations_without_a_list_alone(self):
        self.type("First.")
        self.cite(VALE, style="ieee")
        self.type(" Second.")
        self.cite(FEN)
        self.body.createTextCursorByRange(self.mark()).setString("")
        self.files.before_save(self.context, self.document)
        self.assertEqual(self.mark().getString(), "[2]")

    def test_other_citations_wait_when_updates_are_delayed(self):
        self.type("Claim.")
        self.cite(VALE, style="ieee")
        self.assertEqual(self.restyle(delay_updates=True), [])
        self.view().gotoRange(self.body.getStart(), False)
        self.assertEqual(self.cite(FEN, style="ieee"), [])
        self.assertEqual(self.body.getString().count("[1]"), 2)
        self.assertEqual(self.command("refresh"), [])
        self.assertIn("[2]", self.body.getString())
        self.assertEqual(self.restyle(), [])
        self.assertTrue(self.preferences["delay_updates"])

    def test_unchanged_apply_and_cancel_leave_even_pasted_fields_alone(self):
        self.paste_from_word()
        self.document.setModified(False)
        undo = self.document.getUndoManager()
        before = self.writer.Writer(self.document).read(), undo.getAllUndoActionTitles()
        self.assertEqual(self.restyle(), [])
        with patch.object(self.menu, "dialog", side_effect=self.writer.WriterError("cancelled")):
            self.assertEqual(self.command("restyle"), [])
        self.assertEqual((self.writer.Writer(self.document).read(), undo.getAllUndoActionTitles()), before)
        self.assertFalse(self.document.isModified())

    def test_preferences_apply_only_to_the_paper_the_dialog_showed(self):
        self.type("Claim.")
        self.cite(VALE)

        def meanwhile(selected, **_):
            self.mark().setString("")
            return {**selected, "include_url": True}

        with patch.object(self.menu, "dialog", meanwhile):
            self.assertEqual(self.command("restyle"), [self.words["field-changed"]])

    def test_the_time_a_person_takes_in_a_dialog_is_not_counted(self):
        self.type("Claim.")
        self.cite(VALE)

        def comparing_the_styles(styles, selected, **_):
            time.sleep(3)
            return {**selected, "style": styles.index("MLA")}

        deadline, self.session.DEADLINE = self.session.DEADLINE, 2
        self.addCleanup(setattr, self.session, "DEADLINE", deadline)
        with patch.object(self.menu, "dialog", comparing_the_styles):
            self.assertEqual(self.command("restyle"), [])
        self.assertEqual(self.mark().getString(), "(Vale)")

    def edit_entries(self, change):
        """Edit Bibliography, where `change` is what the person does in its window."""
        seen = []

        def window(entries):
            words = self.menu.Wording(entries)
            seen.append([entry[1:] for entry in entries])
            change(words)
            return words.changes()

        self.addCleanup(setattr, self.menu, "entries_dialog", self.menu.entries_dialog)
        self.menu.entries_dialog = window
        said = self.command("edit_bibliography")
        return said, seen[0] if seen else None

    def test_entries_of_the_bibliography_can_be_left_out_and_reworded(self):
        nothing = [self.words["no-entries"]]
        self.assertEqual(self.edit_entries(lambda _: None), (nothing, None))
        self.type("Claim.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        self.assertEqual(self.edit_entries(lambda _: None), (nothing, None))
        self.command("add_bibliography")
        first = self.body.getString()
        fen, vale = first.splitlines()[-2:]
        self.assertTrue(fen.startswith("Fen") and vale.startswith("Vale"))

        # Looking changes nothing.
        before = self.everything()
        self.assertEqual(self.edit_entries(lambda _: None), ([], [[fen, None], [vale, None]]))
        self.assertEqual(self.everything(), before)

        def reword(words):
            words.write(0, "Fen, R., in\nher own words.")
            words.write(1, "")
            self.assertEqual(words.listed()[1], self.words["left-out"].format(entry=vale))
            self.assertTrue(words.can_omit(1) and not words.can_omit(0))

        self.assertEqual(self.edit_entries(reword)[0], [])
        own = "Fen, R., in her own words."
        self.assertEqual(self.body.getString().splitlines()[-1], own)
        self.assertNotIn(vale, self.body.getString())
        self.assertIn("(Vale, 2024)", self.body.getString())
        # They stay through a refresh, and one Undo takes them back.
        self.assertEqual(self.command("refresh"), [])
        self.assertEqual(self.body.getString().splitlines()[-1], own)

        def restore(words):
            words.own = [None, None]

        self.assertEqual(self.edit_entries(restore), ([], [[fen, own], [vale, ""]]))
        self.assertEqual(self.body.getString(), first)
        self.document.getUndoManager().undo()
        self.assertEqual(self.body.getString().splitlines()[-1], own)

    def test_a_comment_never_moves_to_another_works_entry(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        self.type(" Also")
        self.cite(reference("Reed, Una", "Rain over Hills", 2022))
        self.command("add_bibliography")
        listed = self.document.getTextSections().getByIndex(0).getAnchor()
        self.comment(self.within(listed, 0, 3), "Wrong year?")

        def marked():
            return [field.getAnchor().String for field in self.writer.iterate(self.document.getTextFields())
                    if field.supportsService("com.sun.star.text.textfield.Annotation")]

        self.assertEqual(marked(), ["Fen"])
        self.assertEqual(self.edit_entries(lambda words: words.write(0, "My own words."))[0], [])
        self.assertEqual(marked(), ["My own words."])
        # With its entry left out, it is on the whole list.
        self.assertEqual(self.edit_entries(lambda words: words.write(0, ""))[0], [])
        self.assertEqual(self.comments(), ["Wrong year?"])
        rest = self.document.getTextSections().getByIndex(0).getAnchor().String
        self.assertTrue("Reed" in rest and "Vale" in rest and "Fen" not in rest)
        self.assertEqual(marked(), [rest])

    def test_looking_at_the_entries_leaves_word_fields_pasted_elsewhere(self):
        self.type("First.")
        self.command("add_bibliography")
        self.view().gotoStart(False)
        self.paste_from_word()
        before = self.everything()
        self.assertEqual(self.edit_entries(lambda _: None)[0], [])
        self.assertEqual(self.everything(), before)
        self.assertEqual(len(self.writer.from_word(self.document)), 1)

    def test_entries_are_written_only_into_the_document_they_were_shown_for(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        self.command("add_bibliography")

        def meanwhile(words):
            words.write(1, "My own words.")
            self.mark().setString("")

        self.assertEqual(self.edit_entries(meanwhile)[0], [self.words["field-changed"]])
        self.assertNotIn("My own words.", self.body.getString())

    def test_a_bibliography_changed_by_hand_is_not_written_over_by_one_entry(self):
        self.type("Claim.")
        self.cite(VALE)
        self.command("add_bibliography")
        paragraphs = [each for each in self.writer.every_paragraph(self.document) if each.getString().startswith("Vale")]
        self.body.insertString(paragraphs[0].getEnd(), " By hand.", False)
        before = self.everything()
        self.assertEqual(self.edit_entries(lambda _: None), ([self.words["kept-edited"]], None))
        self.assertEqual(self.everything(), before)

    def unlink(self, confirm=True, meanwhile=None):
        def window(text):
            self.said.append(text)
            if meanwhile:
                meanwhile()
            if not confirm:
                raise self.writer.WriterError("cancelled")

        with patch.object(self.menu, "unlink_dialog", window):
            return self.command("unlink")

    # Citations that came back as plain text.

    def typed_library(self):
        """A library that has all the invented works but Harrow's."""
        library = self.folder / "typed.bib"
        library.write_text("".join(
            f"@article{{{key}, author = {{{author}}}, title = {{{title}}}, "
            f"journal = {{Journal of Invented Places}}, year = {{{year}}}}}\n" for key, author, title, year in (
                ("fen2021", "Fen, Tavi", "Invented harbours", 2021),
                ("vale2019", "Vale, Mira and Ito, Kei", "Estuary lanterns", 2019),
                ("moss2020x", "Moss, Tern", "Invented mirrors", 2020),
                ("moss2020y", "Moss, Tern", "Invented lanterns", 2020),
                ("orr2016", "Orr, Lin and Dale, Ana", "River walls", 2016))))
        settings = self.requests.parent / "settings.json"
        before = settings.read_text() if settings.exists() else None
        settings.write_text(json.dumps({"schema_version": 2, "library": {"bibtex": str(library)}}))
        self.addCleanup(lambda: settings.unlink() if before is None else settings.write_text(before))

    def typed_paper(self, *paragraphs):
        """The invented paper of the Word pane's own test."""
        self.typed_library()
        self.body.setString("\r".join([*(paragraphs or (
            "Harbours grow (Fen, 2021, p. 4) and shine (see Vale & Ito, 2019; Fen, 2021).",
            "Fen (2021) counts lamps, and (Moss, 2020a) and (Moss, 2020b) mirrors (Harrow, 2018).",
            "Walls (Orr et al., 2016) stand (Fen, 2021, p. 4).")),
            "References",
            "Fen, T. (2021). Invented harbours. Journal of Invented Places.",
            "Harrow, J. (2018). A paper nobody has. Journal of Invented Places.",
            "Moss, T. (2020a). Invented lanterns. Journal of Invented Places.",
            "Moss, T. (2020b). Invented mirrors. Journal of Invented Places.",
            "Orr, L., & Dale, A. (2016). River walls. Journal of Invented Places.",
            "Vale, M., & Ito, K. (2019). Estuary lanterns. Journal of Invented Places."]))

    def find_citations(self, *answers):
        """Each answer changes one review the person sees; without one more, they cancel."""
        self.reviews, answers = [], list(answers)

        def window(rows, changes, message):
            review = self.menu.Review(rows)
            self.reviews.append((review, changes, message))
            if not answers:
                raise self.menu.WriterError("cancelled")
            (answers.pop(0) or (lambda _: None))(review)
            return review.answer()

        with patch.object(self.menu, "typed_dialog", window):
            return self.command("find_citations")

    def live_citations(self):
        return [" ".join(field["text"].split()) for field in self.writer.Writer(self.document).read()["fields"]]

    def test_typed_citations_live_again_in_the_same_words_and_one_undo(self):
        self.typed_paper()
        before = self.body.getString()
        self.assertEqual(self.find_citations(), [])
        self.assertEqual(self.live_citations(), [])
        self.assertFalse(self.document.getUndoManager().isUndoPossible()
                         and "Citations" in self.document.getUndoManager().getCurrentUndoActionTitle())
        rows = self.reviews[0][0].rows
        self.assertEqual([(row["text"], row["ticked"]) for row in rows], [
            ("(Fen, 2021, p. 4)", True), ("(see Vale & Ito, 2019; Fen, 2021)", False), ("Fen (2021)", False),
            ("(Moss, 2020a)", True), ("(Moss, 2020b)", True), ("(Harrow, 2018)", False),
            ("(Orr et al., 2016)", False), ("(Fen, 2021, p. 4)", True)])

        def also_fen(review):
            self.assertFalse(review.can(5))
            review.tick(2, True)
        self.assertEqual(len(self.find_citations(also_fen)), 1)
        self.assertEqual(self.live_citations(), ["(Fen, 2021, p. 4)", "(2021)", "(Moss, 2020a)", "(Moss, 2020b)", "(Fen, 2021, p. 4)"])
        self.assertEqual(" ".join(self.body.getString().split()), " ".join(before.split()))
        # What is live is no longer offered.
        self.assertEqual(self.find_citations(), [])
        self.assertEqual([row["text"] for row in self.reviews[0][0].rows],
                         ["(see Vale & Ito, 2019; Fen, 2021)", "(Harrow, 2018)", "(Orr et al., 2016)"])
        self.assertEqual(self.command("refresh"), [])
        self.document.getUndoManager().undo()
        self.assertEqual((self.live_citations(), self.body.getString()), ([], before))
        # The author in the sentence is part of what the list says.
        narrative = self.menu.Review([{**rows[2], "becomes": "Fen (2021a)", "ticked": True}])
        self.assertEqual(narrative.listed(), ("\u2611 Fen (2021) \u2192 Fen (2021a)",))
        self.assertEqual(self.writer.read_prefs(self.document.getDocumentProperties().getUserDefinedProperties()), [])

    def test_a_mark_left_for_a_citation_is_filled_with_the_work_its_words_name(self):
        self.typed_library()
        self.body.setString("Harbours [cite: Fen, invented harbours, p. 4] and [cite: Moss, 2020] and [cite: bananas].")
        before = self.body.getString()
        self.find_citations()
        rows = self.reviews[0][0]
        self.assertEqual([(row["text"], row["ticked"]) for row in rows.rows], [
            ("[cite: Fen, invented harbours, p. 4]", True), ("[cite: Moss, 2020]", False), ("[cite: bananas]", False)])
        self.assertEqual(rows.listed()[0], "\u2611 [cite: Fen, invented harbours, p. 4] \u2192 (Fen, 2021, p. 4)")
        self.assertFalse(rows.can(2))
        self.assertEqual(self.body.getString(), before)
        # Nothing was typed again, so nothing is said of an old reference list.
        self.assertEqual(self.find_citations(None), [])
        self.assertEqual(self.live_citations(), ["(Fen, 2021, p. 4)"])
        self.assertEqual(self.body.getString(), "Harbours (Fen, 2021, p. 4) and [cite: Moss, 2020] and [cite: bananas].")
        self.document.getUndoManager().undo()
        self.assertEqual((self.live_citations(), self.body.getString()), ([], before))

    def test_a_typed_citation_never_gets_words_the_person_has_not_seen(self):
        self.typed_paper("Glass (Moss, 2020a) and lamps (Moss, 2020b).")
        before = self.body.getString()
        self.assertEqual(self.find_citations(lambda review: review.tick(0, False)), [])
        (_, _, first), (again, _, second) = self.reviews
        self.assertIsNone(first)
        self.assertTrue(second)
        self.assertIn("(Moss, 2020)", again.notes(1))
        self.assertEqual(again.listed()[1], "\u2611 (Moss, 2020b) \u2192 (Moss, 2020)")
        self.assertEqual(self.body.getString(), before)
        self.find_citations(lambda review: review.tick(0, False), None)
        self.assertEqual(self.body.getString().splitlines()[0], "Glass (Moss, 2020a) and lamps (Moss, 2020).")

    def test_a_typed_citation_with_more_than_text_is_left(self):
        text = "One (Fen, 2021) two (Fen, 2021) three (Fen, 2021) four (Fen, 2021)."
        self.typed_paper(text, "Five (Fen, 2021).", "Six (Fen, 2021).")
        at = [index for index in range(len(text)) if text.startswith("(Fen", index)]
        start = lambda index: self.within(self.body.getStart(), at[index], 11)  # noqa: E731
        start(0).CharWeight = 150.0
        self.comment(start(1), "Which one?")
        bookmark = self.document.createInstance("com.sun.star.text.Bookmark")
        bookmark.Name = "invented"
        self.body.insertTextContent(start(2), bookmark, True)
        start(3).CharColor = 0xAA0000
        paragraphs = list(self.writer.inside(self.body))
        self.document.RecordChanges = True
        self.body.insertString(paragraphs[1].getStart(), "Yes: ", False)
        self.document.RecordChanges = False
        self.find_citations(None)
        self.assertEqual([row["can"] for row in self.reviews[0][0].rows], [False, False, False, True, False, True])
        self.assertEqual(self.live_citations(), ["(Fen, 2021)"] * 2)
        self.assertEqual((start(0).CharWeight, start(3).CharColor), (150.0, 0xAA0000))
        self.assertEqual(self.comments(), ["Which one?"])

    def test_typed_citations_wait_when_the_paper_changed_under_the_review(self):
        self.typed_paper("Glass (Fen, 2021).")

        def type_on(_):
            self.body.insertString(self.body.getStart(), "Now ", False)
        self.assertEqual(self.find_citations(type_on), [self.words["typed-changed"]])
        self.assertEqual((self.live_citations(), self.body.getString()[:9]), ([], "Now Glass"))

        def mark_bold(_):
            self.within(self.body.getStart(), 10, 11).CharWeight = 150.0
        self.assertEqual(self.find_citations(mark_bold), [self.words["typed-changed"]])
        self.assertEqual(self.live_citations(), [])
        self.assertEqual(self.within(self.body.getStart(), 10, 11).CharWeight, 150.0)

    def test_typed_citations_leave_pasted_word_fields_until_the_answer(self):
        self.paste_from_word()
        kept = self.body.getString()
        self.type(".\rGlass (Orr & Dale, 2016).\rReferences\r"
                  "Orr, L., & Dale, A. (2016). River walls. Journal of Invented Places.")
        self.typed_library()
        self.document.setModified(False)
        self.assertEqual(self.find_citations(), [])
        self.assertNotIn("(Fen, 2023)", [row["text"] for row in self.reviews[0][0].rows])
        self.assertEqual((len(self.writer.from_word(self.document)), self.document.isModified()), (1, False))

        def only_orr(review):
            for at, row in enumerate(review.rows):
                review.tick(at, "Orr" in row["text"])
            self.assertEqual(sum(review.ticked), 1)
        self.assertIn("1 other citation ", self.reviews[0][1])
        self.assertIn("1 citation works", " ".join(self.find_citations(only_orr, None)))
        self.assertEqual((self.writer.from_word(self.document), len(self.live_citations())), ([], 3))
        self.assertTrue(self.body.getString().startswith(kept))
        self.document.getUndoManager().undo()
        self.assertEqual(len(self.writer.from_word(self.document)), 1)

    def test_typed_citations_wait_when_undo_is_not_theirs(self):
        self.typed_paper("Glass (Moss, 2020a) and lamps (Moss, 2020b).")
        before, manager = self.body.getString(), self.document.getUndoManager()
        manager.enterUndoContext("Another step")
        self.find_citations(None)
        manager.leaveUndoContext()
        self.assertEqual((self.live_citations(), self.body.getString()), ([], before))
        manager.lock()
        self.find_citations(None)
        manager.unlock()
        self.assertEqual((self.live_citations(), self.body.getString()), ([], before))
        self.find_citations(None)
        self.assertEqual(len(self.live_citations()), 2)

    def test_deleted_and_hidden_words_say_nothing_about_a_typed_citation(self):
        entry = "Moss, T. (2020a). Invented lanterns. Journal of Invented Places."
        for hide in (True, False):
            self.typed_paper("Glass (Moss, 2020a) and lamps (Moss, 2020b).")
            self.find_citations()
            self.assertTrue(all(self.reviews[0][0].ticked))
            at = self.body.getString().replace("\r\n", "\n").index(entry)
            place = self.within(self.body.getStart(), at, len(entry))
            if hide:
                place.CharHidden = True
            else:
                self.document.RecordChanges = True
                place.String = ""
                self.document.RecordChanges = False
            self.find_citations()
            self.assertFalse(self.reviews[0][0].ticked[0])

    def test_typed_citations_in_hidden_text_and_long_fields_are_left(self):
        self.typed_paper("One (Fen, 2021).", "Two (Fen, 2021).", "Three (Fen, 2021).", "Four (Fen, 2021).",
                         "Five (Fen, 2021).")
        paragraphs = list(self.writer.inside(self.body))
        section = self.document.createInstance("com.sun.star.text.TextSection")
        self.body.insertTextContent(self.body.createTextCursorByRange(paragraphs[0]), section, True)
        section.IsVisible = False
        field = self.document.createInstance("com.sun.star.text.Fieldmark")
        around = self.body.createTextCursorByRange(paragraphs[1].getEnd())
        around.gotoRange(paragraphs[3].getStart(), True)
        self.body.insertTextContent(around, field, True)
        self.find_citations()
        self.assertEqual([row["can"] for row in self.reviews[0][0].rows], [True, False, True, True])

    def test_typed_citations_need_a_style_that_cites_in_the_text(self):
        self.type("Claim.")
        self.cite(VALE, style="chicago-notes-bibliography")
        self.typed_paper("Glass (Fen, 2021).")
        self.assertEqual(self.find_citations(), [self.words["typed-notes"]])
        self.typed_paper("Nothing here.")
        self.assertEqual(self.find_citations(), [self.words["typed-none"]])

    def test_unlink_asks_only_when_there_is_something_to_unlink(self):
        self.assertEqual(self.unlink(), [self.words["refusal-no-citations"]])
        self.paste_from_word()
        self.document.setModified(False)
        undo = self.document.getUndoManager()

        def state():
            return self.writer.Writer(self.document).read(), self.body.getString(), undo.getAllUndoActionTitles()

        before = state()
        self.assertEqual(self.unlink(confirm=False), [self.words["unlink-body"]])
        self.assertEqual(state(), before)
        self.assertFalse(self.document.isModified())

    def test_unlink_keeps_the_paper_and_one_undo_brings_back_every_link(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" as shown.")
        for kind in ("Footnote", "Endnote"):
            note = self.document.createInstance("com.sun.star.text." + kind)
            self.body.insertTextContent(self.body.getEnd(), note, False)
            self.view().gotoRange(note.getEnd(), False)
            self.assertEqual(self.cite(FEN), [])
        cell = self.table()
        self.view().gotoRange(cell.getEnd(), False)
        self.assertEqual(self.cite(VALE), [])
        self.view().gotoRange(self.body.getEnd(), False)
        self.assertEqual(self.command("add_bibliography"), [])
        body = self.writer.Writer(self.document).fields()[0][1].getAnchor()
        self.within(body, 5).String = " here"
        name = self.within(body, 1, 4)
        name.CharWeight = 150.0
        name.ParaLeftMargin = 1270
        bookmark = self.document.createInstance("com.sun.star.text.Bookmark")
        bookmark.Name = "Author"
        self.body.insertTextContent(name, bookmark, True)
        self.comment(self.within(body, 1, 4), "Which edition?")
        self.document.RecordChanges = True
        self.within(body, 7, 2).String = ""

        def paper():
            author = self.document.getBookmarks().getByName("Author").getAnchor()
            return (self.shown(), cell.getString(), self.document.getFootnotes().getByIndex(0).getString(),
                    self.document.getEndnotes().getByIndex(0).getString(), self.comments(), self.document.RecordChanges,
                    author.String, author.CharWeight, author.ParaLeftMargin)

        before = paper()
        self.assertIn("[", before[0])
        live = self.writer.Writer(self.document).read()
        self.assertEqual(len(live["fields"]), 5)
        self.assertTrue(live["properties"])
        self.assertEqual(self.unlink(), [self.words["unlink-body"] + "\n\n" + self.words["unlink-tracked"]])
        plain = self.writer.Writer(self.document).read()
        self.assertEqual((plain["fields"], plain["properties"]), ([], []))
        self.assertEqual(paper(), before)
        undo = self.document.getUndoManager()
        undo.undo()
        self.assertEqual(self.writer.Writer(self.document).read(), live)
        self.assertEqual(paper(), before)
        undo.redo()
        self.assertEqual(self.writer.Writer(self.document).read(), plain)
        self.assertEqual(paper(), before)

    def test_unlink_takes_a_word_field_and_a_mark_added_while_the_question_is_open(self):
        self.paste_from_word()
        other = self.document.createInstance("com.sun.star.text.Fieldmark")
        self.body.insertTextContent(self.body.getStart(), other, False)
        self.writer.set_code(other, "ADDIN Other")
        original = self.names()[0]

        def codes():
            return [code for code, _ in self.writer.fields_from_word(self.document)]

        live = codes()

        def meanwhile():
            self.type(" and my words")
            last = self.body.createTextCursorByRange(self.body.getEnd())
            last.goLeft(len("my words"), True)
            self.writer.Writer(self.document).attach(last, original + "more", False)

        self.assertEqual(self.unlink(meanwhile=meanwhile), [self.words["unlink-body"]])
        self.assertEqual(self.names(), ())
        self.assertIn("(Fen, 2023) and my words", self.body.getString())
        self.assertEqual(codes(), ["ADDIN Other"])
        undo = self.document.getUndoManager()
        undo.undo()
        self.assertEqual(set(self.names()), {original, original + "more"})
        self.assertEqual(codes(), live)
        undo.redo()
        self.assertEqual(codes(), ["ADDIN Other"])
        self.assertEqual(self.names(), ())

    def test_unlink_leaves_other_marks_sections_and_properties(self):
        self.type("Claim.")
        self.cite(VALE)
        writer = self.writer.Writer(self.document)
        writer.attach(self.within(self.body.getStart(), 0, 5), "Claim", False)
        writer.attach(self.body.getStart(), "Chapter", True)
        writer.properties.addProperty("Editor", self.writer.REMOVABLE, "Lee")
        before = self.body.getString()
        self.assertEqual(self.unlink(), [self.words["unlink-body"]])
        self.assertEqual(self.names(), ("Claim",))
        self.assertEqual(self.document.getTextSections().getElementNames(), ("Chapter",))
        self.assertEqual(writer.properties.getPropertyValue("Editor"), "Lee")
        self.assertEqual(self.body.getString(), before)

    def test_a_failed_unlink_puts_everything_back(self):
        self.paste_from_word()
        before = self.writer.Writer(self.document).read(), self.body.getString()
        set_prefs = self.writer.set_prefs

        def fail_after_removal(properties, prefs):
            set_prefs(properties, prefs)
            if not prefs:
                raise RuntimeError

        with patch.object(self.writer, "set_prefs", fail_after_removal):
            self.assertEqual(self.unlink(), [self.words["unlink-body"], self.words["failed"]])
        self.assertEqual((self.writer.Writer(self.document).read(), self.body.getString()), before)

    def ask_to_edit(self, index=0):
        """Edit Citation on one of the citations: what the picker opens on."""
        mark = self.mark(index)
        # A single superscript has no interior caret position. Select it whole.
        self.view().gotoRange(mark if len(mark.String) < 2 else self.within(mark, 1), False)
        opened = []
        keep, self.menu.open_picker = self.menu.open_picker, opened.append
        try:
            self.assertEqual(self.command("change_citation"), [])
        finally:
            self.menu.open_picker = keep
        self.assertEqual(len(opened), 1)
        self.assertEqual(opened[0]["correction"]["document"], self.document.RuntimeUID)
        self.opening = opened[0]["token"]
        return opened[0]["correction"]

    def correct(self, asked, *cites, unsorted=False):
        """The picker's answer to it."""
        return self.cite(corrected={"asked": asked, "cites": cites, "unsorted": unsorted})

    def everything(self):
        marks = self.document.getReferenceMarks()
        return self.body.getString(), [marks.getByIndex(index).Name for index in range(marks.Count)]

    def test_leaving_the_picker_leaves_the_citation_exactly_as_it_was(self):
        self.type("Claim.")
        self.cite(VALE)
        self.document.setModified(False)
        before = self.everything()
        asked = self.ask_to_edit()
        self.assertEqual(asked["code"], before[1][0])
        self.assertTrue(asked["style"].endswith("apa"), asked["style"])
        # Esc sends nothing, so nothing more happens here.
        self.assertEqual(self.everything(), before)
        self.assertFalse(self.document.isModified())

    def test_a_cursor_in_a_citation_is_told_from_one_beside_it(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" More words.")
        on = lambda place: (self.view().gotoRange(place, False),  # noqa: E731
                            self.writer.Writer(self.document, live=True).on_citation())[1]
        mark = self.mark()
        self.assertTrue(on(self.within(mark, 3)))
        self.assertTrue(on(mark))
        self.assertFalse(on(mark.getStart()) or on(mark.getEnd()) or on(self.body.getStart()))

    def test_edit_selection_must_be_one_whole_citation(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" Another.")
        self.cite(VALE)
        first, second = self.mark(), self.mark(1)
        before = self.everything()
        with patch.object(self.menu, "open_picker") as opened:
            for start, end in [(first.getStart(), second.getStart()), (self.within(first, 1), self.within(first, 4))]:
                self.view().gotoRange(start, False)
                self.view().gotoRange(end, True)
                self.assertEqual(self.command("change_citation"), [self.words["not-in-citation"]])
                opened.assert_not_called()
                self.assertEqual(self.everything(), before)
            self.view().gotoRange(first, False)
            self.assertEqual(self.command("change_citation"), [])
            opened.assert_called_once()
            asked = opened.call_args.args[0]["correction"]
        change = {"kept": {"index": 0, "was": {}, "now": {"locator": {"term": "page", "value": "48"}}}}
        self.assertEqual(self.correct(asked, change), [])
        self.assertEqual(self.mark().getString(), "(Vale, 2024, p. 48)")
        self.assertEqual(self.mark(1).getString(), "(Vale, 2024)")
        self.assertIn(asked["code"], before[1])
        self.assertEqual(set(before[1]) - set(self.everything()[1]), {asked["code"]})

    def test_an_edited_citation_goes_back_with_every_change(self):
        self.type("Claim.")
        self.cite(VALE)
        undo = self.document.getUndoManager()
        self.assertEqual(undo.getCurrentUndoActionTitle(), self.menu.WORDS["step-insert"])
        held = self.items()[0]
        now = {"locator": {"term": "page", "value": "41"}, "prefix": "see ", "suffix": " and after", "form": "year-only"}
        asked = self.ask_to_edit()
        self.assertEqual(self.correct(asked, {"kept": {"index": 0, "was": {}, "now": now}}, {"new": FEN}), [])
        self.assertEqual(undo.getCurrentUndoActionTitle(), self.menu.WORDS["step-change"])
        self.assertEqual(self.document.getReferenceMarks().Count, 1)
        text = self.mark().getString()
        for part in ("see 2024", "p. 41", "and after", "Fen, 2023"):
            self.assertIn(part, text)
        # No library here has either of them. The document's own details stay to the letter.
        kept = self.items()[0]
        for key in ("uris", "itemData"):
            self.assertEqual(kept[key], held[key])
        # And back again, without the second one.
        asked = self.ask_to_edit()
        self.assertEqual(self.correct(asked, {"kept": {"index": 0, "was": now, "now": {}}}), [])
        self.assertEqual(self.mark().getString(), "(Vale, 2024)")
        self.assertEqual(self.items(), [held])

    def paste_from_word(self):
        """A citation from a Word file after two sentences, the first with a citation of Writer's."""
        self.type("Mine.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        code = self.writer.Writer(self.document).read()["fields"][1]["code"]
        self.document.getUndoManager().undo()
        self.type(" pasted: ")
        field = self.document.createInstance("com.sun.star.text.Fieldmark")
        self.body.insertTextContent(self.body.getEnd(), field, False)
        self.writer.set_code(field, "ADDIN " + code.rpartition(" RND")[0])
        cursor = self.body.createTextCursorByRange(field.getAnchor().getEnd())
        cursor.goLeft(1, False)
        self.body.insertString(cursor, "(Fen, 2023)", False)
        self.assertEqual(len(self.writer.from_word(self.document)), 1)

    def test_edit_citation_leaves_word_fields_pasted_elsewhere_until_the_answer(self):
        self.paste_from_word()
        self.document.setModified(False)
        asked = self.ask_to_edit()
        self.assertEqual(len(self.writer.from_word(self.document)), 1)
        self.assertFalse(self.document.isModified())
        kept = {"kept": {"index": 0, "was": {}, "now": {"prefix": "see"}}}
        self.assertEqual(self.correct(asked, kept), [])
        self.assertEqual(self.writer.from_word(self.document), [])
        self.assertIn("(see Vale, 2024)", self.body.getString())
        self.assertIn("(Fen, 2023)", self.body.getString())

    def test_an_edited_citation_keeps_the_order_the_person_gave_it(self):
        self.type("Claim.")
        self.cite(VALE)
        kept = {"kept": {"index": 0, "was": {}, "now": {}}}
        self.assertEqual(self.correct(self.ask_to_edit(), kept, {"new": FEN}), [])
        self.assertEqual(self.mark().getString(), "(Fen, 2023; Vale, 2024)")
        both = [{"kept": {"index": index, "was": {}, "now": {}}} for index in range(2)]
        self.assertEqual(self.correct(self.ask_to_edit(), *both, unsorted=True), [])
        self.assertEqual(self.mark().getString(), "(Vale, 2024; Fen, 2023)")
        self.assertEqual(self.correct(self.ask_to_edit(), *both), [])
        self.assertEqual(self.mark().getString(), "(Fen, 2023; Vale, 2024)")

    def test_a_page_the_style_does_not_print_stops_only_who_asks_for_it(self):
        page = {"locator": {"term": "page", "value": "41"}}
        self.type("Claim.")
        self.cite({**VALE, **page})
        told, = self.restyle("Nature")
        self.assertIn("APA", told)
        kept = {"kept": {"index": 0, "was": page, "now": page}}
        self.assertEqual(self.correct(self.ask_to_edit(), kept, {"new": FEN}), [])
        self.assertEqual(self.items()[0]["locator"], "41")
        before = self.everything()
        more = {"kept": {"index": 1, "was": {}, "now": page}}
        self.assertEqual(self.correct(self.ask_to_edit(), kept, more), [self.words["refusal-locator-not-printed"]])
        self.assertEqual(self.everything(), before)

    def items(self, index=0):
        name = self.document.getReferenceMarks().getByIndex(index).Name
        return json.loads(name[name.index("{"):name.rindex("}") + 1])["citationItems"]

    def test_a_correction_is_one_undo_step(self):
        self.type("Claim.")
        self.cite(VALE)
        before = self.everything()
        asked = self.ask_to_edit()
        kept = {"kept": {"index": 0, "was": {}, "now": {"locator": {"term": "page", "value": "41"}}}}
        corrected = {"asked": asked, "cites": [kept, {"new": FEN}], "unsorted": False}
        self.assertEqual(self.cite(corrected=corrected, opening=self.opening), [])
        self.assertEqual(self.mark().getString(), "(Fen, 2023; Vale, 2024, p. 41)")
        self.assertEqual(self.document.getUndoManager().CurrentUndoActionTitle, self.words["step-change"])
        self.document.getUndoManager().undo()
        self.assertEqual(self.everything(), before)

    def test_an_edit_goes_back_only_to_the_citation_it_came_from(self):
        change = {"kept": {"index": 0, "was": {}, "now": {"locator": {"term": "page", "value": "41"}}}}
        self.type("Claim.")
        self.cite(VALE)
        self.type(" Another.")
        self.cite(VALE)
        # Two alike: the second one was asked for, and a new citation has come before both since.
        asked = self.ask_to_edit(1)
        self.body.insertString(self.body.getStart(), "Before. ", False)
        self.view().gotoRange(self.within(self.body.getStart(), 6), False)
        self.cite(FEN)
        self.assertEqual(self.correct(asked, change), [])
        self.assertEqual(self.body.getString().count("(Vale, 2024, p. 41)"), 1)
        self.assertRegex(self.body.getString(), r"Claim\.? ?\(Vale, 2024\).*Another\.? ?\(Vale, 2024, p\. 41\)")
        # The same answer once more finds the citation changed.
        before = self.everything()
        self.assertEqual(self.correct(asked, change), [self.words["citation-changed"]])
        self.assertEqual(self.everything(), before)

    def test_text_changed_while_the_picker_is_open_stops_the_replacement(self):
        self.type("Claim.")
        self.cite(VALE)
        asked = self.ask_to_edit()
        self.within(self.mark(), 1, 4).setString("VALE")
        before = self.everything()
        change = {"kept": {"index": 0, "was": {}, "now": {"prefix": "see "}}}
        self.assertEqual(self.correct(asked, change), [self.words["kept-edited"]])
        self.assertEqual(self.everything(), before)

    def test_weight_follows_the_unchanged_author_and_a_link_holds_the_citation(self):
        self.type("Claim.")
        self.cite(VALE)
        change = {"kept": {"index": 0, "was": {}, "now": {"prefix": "see "}}}
        asked = self.ask_to_edit()
        self.within(self.mark(), 1, 4).CharWeight = 150.0
        self.assertEqual(self.correct(asked, change), [])
        self.assertEqual(self.within(self.mark(), 5, 4).CharWeight, 150.0)
        asked = self.ask_to_edit()
        link = "https://example.org/author"
        self.within(self.mark(), 5, 4).HyperLinkURL = link
        before = self.everything()
        self.correct(asked, {"kept": {"index": 0, "was": {"prefix": "see "}, "now": {}}})
        self.assertEqual(self.everything(), before)
        self.assertEqual(self.within(self.mark(), 5, 4).HyperLinkURL, link)

    def test_an_edit_of_a_deleted_citation_changes_nothing(self):
        change = {"kept": {"index": 0, "was": {}, "now": {"prefix": "see "}}}
        self.type("Claim.")
        self.cite(VALE)
        self.type(" Another.")
        self.cite(FEN)
        asked = self.ask_to_edit()
        self.mark().setString("")
        before = self.everything()
        self.assertEqual(self.correct(asked, change), [self.words["citation-changed"]])
        self.assertEqual(self.everything(), before)

    def test_an_edit_never_reaches_a_copy_of_the_document(self):
        change = {"kept": {"index": 0, "was": {}, "now": {"prefix": "see "}}}
        self.type("Claim.")
        self.cite(VALE)
        path = self.save_as("copied.odt")
        first, asked = self.document, self.ask_to_edit()
        before = self.everything()
        copy = self.desktop.loadComponentFromURL(path.as_uri(), "_blank", 0, (property_value("AsTemplate", True),))
        self.addCleanup(lambda: (copy.setModified(False), copy.close(True)))
        self.in_front(copy)
        self.body = copy.getText()
        self.assertEqual(self.everything(), before)
        self.assertEqual(self.correct(asked, change), [self.words["citation-changed"]])
        self.assertEqual(self.everything(), before)
        self.in_front(first)
        self.body = first.getText()
        self.assertEqual(self.everything(), before)

    def test_an_edited_citation_keeps_words_the_person_wrote_in_it(self):
        self.type("Claim.")
        self.cite(VALE)
        self.within(self.mark(), 1, 4).setString("VALE")
        self.command("refresh")
        asked, before = self.ask_to_edit(), self.everything()
        # The citation is not changed under words that would no longer fit it.
        said = self.correct(asked, {"kept": {"index": 0, "was": {}, "now": {"prefix": "see "}}})
        self.assertEqual(said, [self.words["kept-edited"]])
        self.assertEqual(self.everything(), before)
        self.assertIn("VALE", self.mark().getString())

    def test_editing_away_from_a_citation_does_not_ask_for_the_main_text(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" More words in the main text.")
        self.assertEqual(self.command("change_citation"), [self.words["not-in-citation"]])

    def test_a_command_with_a_frame_selected_gives_a_message(self):
        self.type("Claim.")
        self.cite(VALE)
        frame = self.document.createInstance("com.sun.star.text.TextFrame")
        self.body.insertTextContent(self.body.getEnd(), frame, False)
        self.document.getCurrentController().select(frame)
        self.command("refresh")  # Raises: LibreOffice then shows the Python traceback.

    def test_a_copied_citation_is_not_lost_without_a_word(self):
        self.type("Claim.")
        self.cite(VALE)
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Copy")
        self.body.insertControlCharacter(self.body.getEnd(), PARAGRAPH_BREAK, False)
        self.type("The same claim ")
        self.dispatch(".uno:Paste")
        self.command("add_bibliography")
        first = self.body.createTextCursor()  # The sentence is now said later instead.
        first.gotoStart(False)
        first.gotoEndOfParagraph(True)
        first.setString("")
        told = self.command("refresh")
        self.assertIn("(Vale, 2024)", self.body.getString())
        self.assertTrue(told or "Lanterns" in self.listed(),
                        "the citation is plain text, and its reference left the bibliography")

    # A thesis is more than one row of paragraphs.

    def table(self):
        table = self.document.createInstance("com.sun.star.text.TextTable")
        table.initialize(1, 2)
        self.body.insertTextContent(self.body.getEnd(), table, False)
        return table.getCellByName("B1")

    def names(self):
        return self.document.getReferenceMarks().getElementNames()

    def time_chicago(self):
        """Seed the first 98 notes so this can run over a slow UNO connection."""
        from writer_adapter_test import island
        writer = self.writer.Writer(self.document)
        with writer.still():
            for n in range(98):
                self.body.insertString(self.body.getEnd(), f" Claim {n}.", False)
                note = self.document.createInstance("com.sun.star.text.Footnote")
                self.body.insertTextContent(self.body.getEnd(), note, False)
                writer.attach(note.createTextCursor(), island(n), False)
        for book in (VALE, FEN):
            self.type(" One more.")
            start = time.monotonic()
            self.assertEqual(self.cite(book, style="chicago-notes-bibliography"), [])
            self.assertEqual(self.answer, "Arrived")
        print(f"Insertion 100 took {time.monotonic() - start:.3f} s", flush=True)
        paper = writer.read()
        self.assertEqual(len(paper["fields"]), 100)
        self.assertEqual(self.document.getFootnotes().getCount(), 100)
        self.assertTrue(all(field["text"] for field in paper["fields"]))
        for _ in range(3):
            start = time.monotonic()
            self.assertEqual(self.command("refresh"), [])
            print(f"Update Citations took {time.monotonic() - start:.3f} s", flush=True)
            self.assertEqual(self.writer.Writer(self.document).read(), paper)

    def test_a_paper_stays_the_same_through_updates_saves_and_reopening(self):
        def cite(n):
            self.assertEqual(self.cite(reference(f"River{n}, Robin", f"Island {n}", 1990 + n)), [])
            self.assertEqual(self.answer, "Arrived")

        def paper():
            read = self.writer.Writer(self.document).read()
            return sorted(field["text"] for field in read["fields"]), self.body.getString()

        for n in range(10):
            self.document.RecordChanges = 4 <= n < 6
            self.type(f" Claim {n}.")
            if n == 3:
                cell = self.table()
                self.view().gotoRange(cell.getEnd(), False)
            elif n == 7:
                note = self.document.createInstance("com.sun.star.text.Footnote")
                self.body.insertTextContent(self.body.getEnd(), note, False)
                self.view().gotoRange(note.getEnd(), False)
            cite(n)
        self.document.RecordChanges = False
        self.type("\r")
        self.assertEqual(self.command("add_bibliography"), [])
        before = paper()
        self.assertEqual(len(before[0]), 11)
        steps = self.document.getUndoManager().getAllUndoActionTitles()
        for _ in range(3):
            self.assertEqual(self.command("refresh"), [])
            self.assertEqual(paper(), before)
        self.assertEqual(self.document.getUndoManager().getAllUndoActionTitles(), steps)
        for name in ("paper.odt", "paper.docx"):
            with self.subTest(name=name):
                path = self.save_as(name)
                if path.suffix == ".docx":
                    self.save()
                self.assertEqual(paper(), before)
                self.document.close(True)
                self.open(path.as_uri())
                self.files.shown(self.context, self.document)
                self.assertEqual(paper()[0], before[0])
                self.assertEqual(self.command("refresh"), [])
                self.assertEqual(paper()[0], before[0])
                self.assertEqual(self.restyle("IEEE"), [])
                self.assertIn("[10]", paper()[0])
                self.document.getUndoManager().undo()
                self.assertEqual(paper()[0], before[0])

    def test_damaged_citation_in_a_paper(self):
        for n in range(30):
            self.type(f" Claim {n}.")
            self.assertEqual(self.cite(reference(f"River{n}, Robin", f"Island {n}", 2020)), [])
            self.assertEqual(self.answer, "Arrived")

        def snapshot():
            return self.writer.Writer(self.document).read(), self.body.getString()

        def rename(old, new):
            writer = self.writer.Writer(self.document)
            mark = self.document.getReferenceMarks().getByName(old)
            anchor = mark.getAnchor()
            cursor = anchor.getText().createTextCursorByRange(anchor)
            writer.loosen(mark)
            writer.attach(cursor, new, False)

        from writer_adapter_test import island_style
        file = island_style(self.folder / "ibis" / "styles")
        for style in ("APA", "IEEE", "Chicago (notes)", "Island Notes"):
            self.assertEqual(self.restyle(style), [])
            if style == "Island Notes":
                file.unlink()
            paper, _ = snapshot()
            self.assertEqual(len(paper["fields"]), 30)
            field = paper["fields"][16]
            code = field["code"]
            second = paper["fields"][22]
            broken_second = "ZOTERO_ITEM CSL_CITATION {} RNDsecond"
            rename(second["code"], broken_second)
            for broken in ("ZOTERO_ITEM CSL_CIT RNDdamaged", 'ZOTERO_ITEM CSL_CITATION {"citationItems":[{"id":"unknown"}]}',
                           "ZOTERO_ITEM CSL_CITATION {bad}"):
                with self.subTest(style=style, broken=broken):
                    rename(code, broken)
                    before = snapshot()
                    told, = self.command("refresh")
                    self.assertIn("17", told)
                    self.assertIn(field["text"][:80], told)
                    self.assertIn("23", told)
                    self.assertIn(second["text"][:80], told)
                    if style == "Chicago (notes)":
                        self.assertIn("footnote 17", told)
                    self.assertNotIn("Swap", told)
                    if style == "Island Notes":
                        self.assertIn(style, told)
                        self.assertIn(".csl", told)
                    self.assertEqual(snapshot(), before)
                    rename(broken, code)
            rename(broken_second, second["code"])
            if style == "Island Notes":
                island_style(file.parent)
                self.addCleanup(file.unlink)
            self.assertEqual(self.command("refresh"), [])
            self.assertEqual(snapshot()[0], paper)

    def test_a_table_takes_citations_in_the_order_of_the_text(self):
        self.type("Claim.")
        self.cite(VALE)
        cell = self.table()
        self.view().gotoRange(cell.getEnd(), False)
        self.assertEqual(self.cite(FEN), [])
        self.assertEqual(cell.getString(), "(Fen, 2023)")
        self.view().gotoRange(self.body.getEnd(), False)
        self.assertEqual(self.cite(VALE), [])
        self.assertEqual([field["text"] for field in self.writer.Writer(self.document).read()["fields"]],
                         ["(Vale, 2024)", "(Fen, 2023)", "(Vale, 2024)"])
        self.assertEqual(self.restyle("Chicago (notes)"), [])
        self.assertEqual(self.document.getFootnotes().getCount(), 3)
        self.assertEqual(self.restyle("APA"), [])
        self.assertEqual(cell.getString(), "(Fen, 2023)")

    def test_a_caption_and_a_header_keep_their_citation_in_a_style_with_notes(self):
        self.type("Claim.")
        self.cite(VALE)
        self.caption("Figure 1. Source: ")
        style = self.document.getStyleFamilies().getByName("PageStyles").getByName("Standard")
        style.HeaderIsOn = True
        header = style.HeaderText
        name = self.names()[0]
        cursor = header.createTextCursorByRange(header.getEnd())
        cursor.setString("(Vale, 2024)")
        self.writer.Writer(self.document).attach(cursor, name[:-10] + "9876543210", False)
        self.assertEqual(self.restyle("Chicago (notes)"), [])
        self.assertEqual(self.document.getFootnotes().getCount(), 1)
        self.assertIn("Vale", header.getString())
        self.assertIn("Vale", self.document.getTextFrames().getByIndex(0).getString())
        self.assertEqual(self.restyle("APA"), [])
        self.assertEqual(self.body.getString().strip(), "Claim. (Vale, 2024)")
        self.assertEqual(header.getString(), "(Vale, 2024)")

    def test_review_marks_go_into_notes_and_back(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" as shown.")
        self.comment(self.within(self.mark(), 0, 12), "Which edition?")
        self.document.RecordChanges = True
        self.body.createTextCursorByRange(self.mark()).setString("")
        self.document.RecordChanges = False
        self.assertEqual(self.restyle("Chicago (notes)"), [])
        self.assertEqual(self.document.getFootnotes().getCount(), 1)
        self.assertEqual(self.comments(), ["Which edition?"])
        self.assertIn("[", self.shown())
        self.assertEqual(self.restyle("APA"), [])
        self.assertEqual(self.comments(), ["Which edition?"])
        self.assertEqual(self.shown(), "Claim. [(Vale, 2024)] as shown.")

    def test_a_table_of_figures_is_not_a_copied_citation(self):
        self.type("Figure 1. Source: ")
        self.cite(VALE)
        self.body.insertControlCharacter(self.body.getEnd(), PARAGRAPH_BREAK, False)
        index = self.document.createInstance("com.sun.star.text.UserIndex")
        self.body.insertTextContent(self.body.getEnd(), index, False)
        index.IsProtected = False
        index.getAnchor().setString("Figure 1. Source: (Vale, 2024) 1")
        self.command("refresh")
        self.assertEqual(self.command("refresh"), [])
        self.assertEqual(len(self.names()), 1)

    # What the person wrote stays theirs: in doubt Ibis leaves it and says so.

    def moved(self):
        """A citation cut and pasted, whose mark grows over what is typed next."""
        self.view().gotoRange(self.mark(), False)
        self.dispatch(".uno:Cut")
        self.dispatch(".uno:Paste")

    def test_typed_words_that_look_like_a_citation_stay_as_typed(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" The incorrect label was “(Vale, 2024)”.")
        told = self.restyle("MLA")
        self.assertEqual(self.body.getString(), "Claim. (Vale) The incorrect label was “(Vale, 2024)”.")
        self.assertEqual(len(self.names()), 1)
        self.assertEqual(told, [self.words["copied"]])
        self.assertEqual(self.restyle("APA"), [])  # Said once.
        self.assertEqual(self.command("refresh"), [self.words["copied"]])  # And when asked to look.

    def test_a_copied_number_is_named_beside_the_other_notices(self):
        self.type("Claim.")
        self.cite(VALE, style="ieee")
        self.type(" The same is said later [1].")
        self.view().gotoRange(self.body.getStart(), False)
        self.assertEqual(self.cite(FEN, style="ieee"), [self.words["copied"]])
        self.assertEqual(self.body.getString().count("[1]"), 2)
        self.within(self.mark(), 1, 1).setString("one")
        told = self.command("refresh")
        self.assertEqual(len(told), 1)
        self.assertIn(self.words["copied"], told[0])
        self.assertTrue(told[0].endswith(self.words["restore-edited"]), told)

    def test_words_after_a_moved_citation_in_a_note_stay(self):
        self.type("Claim.")
        self.cite(VALE)
        self.assertEqual(self.restyle("Chicago (notes)"), [])
        self.moved()
        self.dispatch(".uno:InsertText", Text=" Compare the earlier edition.")
        note = self.document.getFootnotes().getByIndex(0)
        self.assertIn("Compare", self.mark().getString())
        self.restyle("APA")
        self.assertEqual(self.document.getFootnotes().getCount(), 1)
        self.assertIn("(Vale, 2024)", note.getString())
        self.assertIn("Compare the earlier edition.", note.getString())

    def test_a_note_right_after_a_moved_citation_stays(self):
        self.type("Claim. ")
        self.cite(VALE)
        self.moved()
        note = self.document.createInstance("com.sun.star.text.Footnote")
        self.body.insertTextContent(self.view().getEnd(), note, False)
        note.setString("Translations checked.")
        self.view().gotoRange(self.body.getEnd(), False)
        self.assertEqual(self.restyle("MLA"), [])
        self.assertEqual(self.mark().getString(), "(Vale)")
        self.assertEqual(self.document.getFootnotes().getCount(), 1)

    def test_a_citation_with_a_part_under_review_is_left_and_named(self):
        for style, seen in (("MLA", True), ("Chicago (notes)", False)):  # Also with the changes hidden.
            for start, size, typed in ((7, 6, "draft "), (5, 6, ""), (5, 6, "?")):
                with self.subTest(style=style, start=start, typed=typed):
                    self.tearDown()
                    self.setUp()
                    self.type("Claim.")
                    self.cite(VALE)
                    if typed == "draft ":
                        self.within(self.mark(), start).setString(typed)
                    self.document.RecordChanges = True
                    if typed == "?":  # Only added, and part of what the citation then says.
                        size = 0
                        self.within(self.mark(), start).setString(typed)
                    self.within(self.mark(), start, size).setString("")
                    self.document.RecordChanges = False
                    before = self.shown()
                    self.document.ShowChanges = seen
                    told = self.restyle(style)
                    self.document.ShowChanges = True
                    self.assertEqual(self.shown(), before)
                    self.assertEqual(self.document.getFootnotes().getCount(), 0)
                    self.assertEqual(told, [self.words["kept-held-revision"]])

    def test_a_note_in_a_citation_or_bibliography_stays(self):
        self.type("Claim.")
        self.cite(VALE)
        self.command("add_bibliography")
        listed = self.document.getTextSections().getByIndex(0).getAnchor()
        for place in (self.within(self.mark(), 5), self.within(listed, 5)):
            note = self.document.createInstance("com.sun.star.text.Footnote")
            place.getText().insertTextContent(place, note, False)
            note.setString("Translations checked.")
        for style in ("MLA", "Chicago (notes)", "APA"):
            self.assertEqual(self.restyle(style), [self.words["kept-held-note"]])
            self.assertEqual(self.document.getFootnotes().getCount(), 2)
        # In a Word file its text and note stay too, and the open document is as it was.
        self.save_as("noted.docx")
        self.said.clear()
        self.save()
        self.assertEqual(self.said, [self.words["word-held"]])
        self.assertEqual(self.document.getFootnotes().getCount(), 2)
        self.assertEqual(len(self.names()), 1)
        path = self.folder / "noted.docx"
        self.assertEqual(ZipFile(path).read("word/document.xml").count(b"<w:footnoteReference"), 2)

    def test_what_a_person_put_in_a_citation_or_bibliography_stays_and_is_named(self):
        def content(place, service):
            made = self.document.createInstance("com.sun.star.text." + service)
            if service == "TextGraphicObject":
                made.AnchorType = AS_CHARACTER
            place.getText().insertTextContent(place, made, False)

        def deletion(place):
            self.document.RecordChanges = True
            place.goRight(4, True)
            place.setString("")
            self.document.RecordChanges = False

        def link(place):
            place.goRight(4, True)
            place.HyperLinkURL = "https://example.org/"

        planted = {"link": link, "revision": deletion,
                   "picture": lambda place: content(place, "TextGraphicObject"),
                   "note": lambda place: content(place, "Footnote")}
        links = lambda: [portion.HyperLinkURL for portion in self.writer.everything(self.document)
                         if portion.TextPortionType == "Text" and portion.HyperLinkURL]
        causes = json.loads((HERE.parents[1] / "fixtures/held.json").read_text())
        del causes["about"]
        for cause, rule in causes.items():
            if "writer" in rule.get("except", {}):
                continue
            for listed in (False, True):
                with self.subTest(cause=cause, listed=listed):
                    self.tearDown()
                    self.setUp()
                    self.type("Claim.")
                    self.cite(VALE)
                    self.command("add_bibliography")
                    section = self.document.getTextSections().getByIndex(0)
                    planted[cause](self.within(section.getAnchor() if listed else self.mark(), 5))
                    held = section.getAnchor() if listed else self.mark()
                    before, linked = held.getString(), links()
                    self.assertEqual(self.restyle("MLA"), [self.words["kept-held-" + cause]])
                    held = section.getAnchor() if listed else self.mark()
                    self.assertEqual((held.getString(), links()), (before, linked))

    def test_a_note_with_a_long_number_keeps_the_mark_to_its_citation(self):
        """Its number is one place in the text, however many digits it shows."""
        self.document.FootnoteSettings.StartAt = 99
        self.type("Claim.")
        self.cite(VALE)
        note = self.document.createInstance("com.sun.star.text.Footnote")
        self.body.insertTextContent(self.within(self.mark(), 5), note, False)
        self.type(" Next words.")
        self.view().gotoRange(self.body.getEnd(), False)
        self.cite(FEN)
        self.assertEqual(self.restyle("MLA"), [self.words["kept-held-note"]])
        self.assertEqual(self.mark().getString(), "(Vale100, 2024)")
        self.assertEqual(self.shown(), "Claim. (Vale100, 2024) Next words. (Fen)")

    def test_typing_goes_on_in_the_sentence_after_a_note(self):
        self.type("Claim.")
        self.cite(VALE, style="chicago-notes")
        self.dispatch(".uno:InsertText", Text=" Next claim.")
        self.assertEqual(self.document.getFootnotes().getCount(), 1)
        self.assertNotIn("Next", self.document.getFootnotes().getByIndex(0).getString())
        self.assertTrue(self.body.getString().endswith(" Next claim."))
        # In a note the person made, typing goes on there.
        note = self.document.getFootnotes().getByIndex(0)
        self.view().gotoRange(note.getEnd(), False)
        self.cite(FEN)
        self.dispatch(".uno:InsertText", Text=" See also")
        self.assertTrue(note.getString().endswith(" See also"))

    def test_two_raised_numbers_stay_apart(self):
        self.type("Results")
        self.cite(VALE, style="nature")
        self.view().gotoRange(self.mark().getEnd(), False)
        self.cite(FEN)
        self.assertEqual(self.body.getString(), "Results1 2")
        # Also with one put before the others.
        self.view().gotoRange(self.within(self.body, 7), False)
        self.cite(VALE)
        self.assertEqual(self.body.getString(), "Results1 1 2")
        self.assertEqual(len(self.names()), 3)
        self.restyle("APA")
        self.assertEqual(self.body.getString(), "Results(Vale, 2024) (Vale, 2024) (Fen, 2023)")

    # A Word file is never the worse for a save that went wrong.

    def save(self):
        """What the jobs of Jobs.xcu do at Ctrl+S."""
        self.files.saving(self.context, self.document)
        try:
            held = self.files.lent.get(self.document.RuntimeUID)
            self.document.store()
        finally:
            self.files.saved(self.context, self.document)
        return held and held.failed

    def live(self, path):
        if path.suffix == ".rtf":
            return path.read_bytes().count(b"ZOTERO_ITEM")
        return ZipFile(path).read("word/document.xml").count(b"ZOTERO_ITEM")

    def test_a_word_file_waits_for_a_cold_ibis_and_a_silent_one_keeps_the_live_file(self):
        self.type("Claim.")
        self.cite(VALE)
        path = self.save_as("slow.docx")
        cold = self.folder / "cold"
        cold.write_text(f'#!/bin/sh\nsleep 2\nexec {shlex.quote(IBIS)} "$@"\n')
        cold.chmod(0o755)
        with patch.object(self.session, "ibis_command", return_value=str(cold)):
            self.assertIsNone(self.save())
        self.assertEqual(self.live(path), 1)
        self.type(" More.")
        with patch.object(self.session, "ibis_command", return_value=self.silent_helper()), \
                patch.dict(self.session.SAVE_WAIT, {"to-word": (0.5, 1)}):
            start = time.monotonic()
            self.assertTrue(self.save())
            self.assertLess(time.monotonic() - start, 2)
        self.assertIn(b"More.", ZipFile(path).read("word/document.xml"))
        kept = [file for file in self.folder.glob("slow*.docx") if file != path]
        self.assertEqual([self.live(file) for file in kept], [1])
        self.assertIn(kept[0].name, self.said[-1])

    def test_a_save_that_ibis_cannot_finish_leaves_the_last_live_file(self):
        self.type("Claim.")
        self.cite(VALE)
        self.assertEqual(self.answer, "Arrived", self.said)
        path = self.save_as("good.docx")
        failed = self.save()
        self.assertEqual(self.live(path), 1, (failed, self.said))
        self.type(" More.")
        found, self.session.ibis_command = self.session.ibis_command, lambda: "/bin/false"
        self.addCleanup(setattr, self.session, "ibis_command", found)
        self.said.clear()
        self.save()
        beside = [file for file in self.folder.glob("good*.docx") if file != path]
        self.assertEqual([self.live(file) for file in beside], [1])
        self.assertEqual(len(self.said), 1)
        self.assertIn(beside[0].name, self.said[0])
        self.assertEqual(len(self.names()), 1)
        self.type(" And more.")  # The next save has nothing live to keep, and leaves the copy.
        self.save()
        self.assertEqual([self.live(file) for file in self.folder.glob("good*.docx") if file != path], [1])
        self.session.ibis_command = found
        self.type(" At last.")
        self.said.clear()
        failed = self.save()
        self.assertEqual(self.live(path), 1, (failed, self.said))

    def test_a_note_in_a_citation_keeps_the_last_file_that_had_it_live(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        for name in ("kept.docx", "kept.rtf"):
            with self.subTest(name=name):
                path = self.save_as(name)
                self.save()
                self.assertEqual(self.live(path), 2)
                self.said.clear()
                place = self.within(self.mark(), 5)
                note = self.document.createInstance("com.sun.star.text.Footnote")
                self.body.insertTextContent(place, note, False)
                self.save()
                beside = [file for file in self.folder.glob(f"kept*{path.suffix}") if file != path]
                self.assertEqual([self.live(file) for file in beside], [2])
                self.assertEqual(len(self.said), 1)
                self.assertTrue(self.said[0].startswith(self.words["word-held"]))
                self.assertIn(beside[0].name, self.said[0])
                self.type(" More.")  # The next save loses nothing more, and leaves the copy.
                self.save()
                self.assertEqual(self.said[1:], [self.words["word-held"]])
                self.assertEqual(len(list(self.folder.glob(f"kept*{path.suffix}"))), 2)
                note.getAnchor().setString("")
        self.assertEqual(len(self.names()), 2)

    def test_a_change_during_a_save_costs_no_citation(self):
        self.type("Claim.")
        self.cite(VALE)
        lent = self.session.Lent(self.document)
        self.assertIsNone(lent.failed)
        self.body.insertString(self.body.getEnd(), " Typed meanwhile.", False)
        self.assertTrue(lent.give_back(False))
        self.assertTrue(self.document.isModified())
        self.assertEqual(self.body.getString(), "Claim. (Vale, 2024) Typed meanwhile.")
        self.assertEqual(self.restyle("MLA"), [])
        self.assertEqual(self.body.getString(), "Claim. (Vale) Typed meanwhile.")

    def test_a_word_field_that_fails_leaves_nothing_behind(self):
        self.type("Claim.")
        self.cite(VALE)
        self.type(" And")
        self.cite(FEN)
        set_code, calls = self.writer.set_code, []

        def second_fails(field, code):
            calls.append(code)
            if len(calls) == 2:
                raise UnoException("refused", None)
            set_code(field, code)

        self.writer.set_code = second_fails
        self.addCleanup(setattr, self.writer, "set_code", set_code)
        lent = self.session.Lent(self.document)
        self.assertTrue(lent.failed)
        lent.give_back()
        self.assertEqual(self.writer.fields_from_word(self.document), [])
        self.assertEqual(self.body.getString(), "Claim. (Vale, 2024) And (Fen, 2023)")
        self.assertEqual(len(self.names()), 2)

    def test_an_ibis_that_falls_silent_midway_leaves_the_paper_as_it_was(self):
        for number in range(4):
            self.type(f" Claim {number}.")
            self.cite(VALE if number % 2 else FEN)
        self.command("add_bibliography")
        before = self.body.getString(), sorted(self.names()), self.writer.Writer(self.document).read()
        # Ibis itself, up to its last word: the citations are in notes by then.
        silent = self.folder / "silent"
        silent.write_text(f"""#!/usr/bin/python3
import subprocess, sys, time
ibis = subprocess.Popen([{IBIS!r}, *sys.argv[1:]], stdout=subprocess.PIPE)
while header := ibis.stdout.readline():
    body = ibis.stdout.read(2 + int(header.split(b":")[1]))
    if b'"write"' in body[:400] or b'"action":"write"' in body:
        open({str(silent)!r} + ".reached", "w").close()
        time.sleep(30)
    sys.stdout.buffer.write(header + body)
    sys.stdout.buffer.flush()
""")
        silent.chmod(0o755)
        found, deadline = self.session.ibis_command, self.session.DEADLINE
        self.addCleanup(setattr, self.session, "ibis_command", found)
        self.addCleanup(setattr, self.session, "DEADLINE", deadline)
        self.session.ibis_command, self.session.DEADLINE = lambda: str(silent), 4
        self.assertEqual(self.restyle("Chicago (notes)"), [self.words["failed"]])
        self.assertTrue(silent.with_name("silent.reached").exists())
        self.assertEqual(self.document.getFootnotes().getCount(), 0)
        self.assertEqual((self.body.getString(), sorted(self.names()), self.writer.Writer(self.document).read()), before)


class WriterRunner(unittest.TextTestRunner):
    def run(self, test):
        result = super().run(test)
        failed = set()
        for case, _ in result.failures + result.errors:
            # Repeat the whole method once, even if several subtests failed.
            case = getattr(case, "test_case", case)
            if isinstance(case, WriterLiveTest):
                failed.add(case.id().removeprefix("__main__."))
        if failed:
            command = shlex.join(["node", str(HERE / "writer_live.test.mjs"), *sorted(failed)])
            print(f"IBIS={shlex.quote(IBIS)} {command}", file=sys.stderr)
        return result


if __name__ == "__main__":
    unittest.main(testRunner=WriterRunner)
