# SPDX-License-Identifier: MIT
# Run with a Python that imports UNO.
from contextlib import contextmanager, suppress
from copy import deepcopy
import faulthandler
import hashlib
from io import BytesIO
import json
import re
import os
from pathlib import Path
import runpy
import subprocess
import sys
from types import SimpleNamespace
from tempfile import TemporaryDirectory
import time
import unittest
from unittest.mock import MagicMock, Mock, patch
from zipfile import ZipFile

python = Path(__file__).parent / "extension" / "python"
sys.path.insert(0, str(python / "pythonpath"))
from ibis_writer import Writer, WriterError, restore_weight  # noqa: E402

# What the add-on Ibis builds allows: MAX_RESPONSE_BYTES in ibis-link.
MAX_FRAME = 16 << 20


class WriterOpeningTest(unittest.TestCase):
    def setUp(self):
        build = SimpleNamespace(IBIS="ibis", WORDS={}, MAX_FRAME=MAX_FRAME)
        with patch.dict(sys.modules, ibis_build=build):
            from ibis_session import Front
            self.menu = runpy.run_path(str(python / "ibis.py"))
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name, "Invented notes #1.odt")
        self.file.touch()
        self.document = Mock(RuntimeUID="first")
        self.document.getLocation.return_value = self.file.as_uri()
        self.style = {"ZOTERO_PREF_1": "<data"}
        properties = self.document.getDocumentProperties().getUserDefinedProperties()
        properties.getPropertySetInfo().getProperties.return_value = [SimpleNamespace(Name=name) for name in self.style]
        properties.getPropertyValue.side_effect = self.style.get
        self.context = Mock()
        self.context.getDocument.return_value = self.document
        self.controller = self.context.getDesktop().getActiveFrame().getController()
        self.controller.getModel.return_value = self.document
        self.front = Front(MagicMock(), self.document)
        self.front.started, self.front.shown = 1, [(1, self.front.document)]
        self.front.place = Mock(return_value=None)
        self.edit = Mock(return_value=True)
        self.on_citation = Mock(return_value=False)
        self.menu["add_citation"].__globals__.update(
            XSCRIPTCONTEXT=self.context, has_marks=lambda _: False, ibis_command=lambda: "ibis", watch_front=lambda *_: self.front, edit=self.edit,
            Writer=lambda *_, **__: SimpleNamespace(on_citation=self.on_citation))
        command = patch("subprocess.run", return_value=SimpleNamespace(returncode=0))
        self.launch = command.start()
        self.addCleanup(command.stop)

    def test_the_document_the_menu_was_used_in_is_in_front_before_writer_says_so(self):
        self.front.document, self.front.shown = "second", [(1, "first"), (2, "second")]
        self.menu["add_citation"]()
        self.front.documentEventOccured(SimpleNamespace(EventName="OnFocus", Source=self.document))
        self.assertEqual(self.front.at(self.front.shown[-1][0] + 1), "first")
        self.assertEqual(len(self.front.shown), 3)

    def test_the_moment_the_add_on_starts_is_no_sight_of_a_document(self):
        self.assertIsNone(self.front.at(self.front.started))
        self.assertEqual(self.front.at(self.front.started + 1), "first")

    def test_adoption_is_decided_before_the_picker_and_only_for_the_checked_snapshot(self):
        launch = self.menu["add_citation"]
        shown = {"fields": ["invented"]}
        answers = iter([False, True])

        def preflight(writer, command, confirm_zotero):
            self.assertEqual(command, "adoption")
            self.launch.assert_not_called()
            writer.snapshot = shown
            return None, None if confirm_zotero() else "cancelled"

        launch.__globals__.update(has_marks=lambda _: True, run=preflight, ask=lambda _: next(answers),
                                  WORDS={"adopt-zotero": "Adopt?"})
        launch()
        self.launch.assert_not_called()
        launch()
        opening = self.front.opening[0]
        self.assertNotIn("invented", repr(self.launch.call_args))
        self.menu["insert_for"]("a" * 32, "2", "2", "1", opening)
        self.assertEqual(self.edit.call_args.kwargs["approved"], shown)
        # Delivery must not put a question behind the picker, even after a change.
        accepted = []

        def deliver(writer, command, *args, confirm_zotero, **kwargs):
            writer.snapshot = current
            accepted.append(confirm_zotero())
            return None, "cancelled"

        edit = self.menu["edit_document"]
        with patch.dict(edit.__globals__, working=MagicMock(), Writer=MagicMock(), run=deliver,
                        from_word=Mock(return_value=False), remember=Mock(), WORDS={"step-insert": "Insert"}):
            for current in (deepcopy(shown), {"fields": ["changed"]}):
                edit("insert", "a" * 32, document=self.document, approved=shown)
        self.assertEqual(accepted, [True, False])

    def test_saved_file_is_private_and_only_the_same_opening_can_insert(self):
        self.menu["add_citation"]()
        command = self.launch.call_args
        self.assertEqual(command.args[0], ["ibis", "libreoffice", "open"])
        payload = json.loads(command.kwargs["input"])
        self.assertEqual(payload["document"], {
            "identity": hashlib.sha256(str(self.file).encode()).hexdigest(), "name": self.file.name})
        self.assertEqual(payload["properties"], [["ZOTERO_PREF_1", "<data"]])
        self.assertNotIn(str(self.file.parent), repr(command))
        token = payload["token"]

        def deliver():
            self.menu["insert_for"]("a" * 32, "2", "2", "1", token)

        deliver()
        self.edit.assert_called_once_with("insert", "a" * 32, document=self.document, correcting=False, place=None)
        self.edit.reset_mock()
        self.document.RuntimeUID = "reopened"
        deliver()
        self.document.RuntimeUID = "first"
        other = self.file.parent / "other" / self.file.name
        other.parent.mkdir()
        other.touch()
        self.document.getLocation.return_value = other.as_uri()
        deliver()
        self.document.getLocation.return_value = self.file.as_uri()
        self.menu["add_citation"]()
        deliver()
        self.edit.assert_not_called()

    def test_correction_is_bound_to_one_launch_and_one_unsaved_model(self):
        self.document.hasLocation.return_value = False
        field = {"document": "first", "code": "Invented citation", "id": "b1", "text": "(Vale, 2024)"}
        self.edit.return_value = field
        self.menu["change_citation"]()
        self.edit.assert_called_once_with("change", document=self.document)
        self.assertEqual(self.launch.call_args.args[0], ["ibis", "libreoffice", "open"])
        payload = json.loads(self.launch.call_args.kwargs["input"])
        self.assertEqual(payload["correction"], field)
        token = payload["token"]
        self.menu["change_citation"]()
        latest = json.loads(self.launch.call_args.kwargs["input"])["token"]
        self.edit.reset_mock()
        self.menu["insert_for"]("a" * 32, "2", "2", "1", token)
        self.document.RuntimeUID = "second"
        self.menu["insert_for"]("a" * 32, "2", "2", "1", latest)
        self.edit.assert_not_called()
        self.document.RuntimeUID = "first"
        self.menu["insert_for"]("a" * 32, "2", "2", "1", latest)
        self.edit.assert_called_once_with("insert", "a" * 32, document=self.document, correcting=True, place=None)

    def test_an_unreadable_or_switched_citation_never_becomes_an_insertion(self):
        self.on_citation.return_value = True
        for reply in [False, None, {"document": "second"}]:
            self.edit.return_value = reply
            self.menu["add_citation"]()
            self.edit.assert_called_with("change", document=self.document)
            self.launch.assert_not_called()

    def test_return_after_visiting_another_document_still_checks_the_original(self):
        self.menu["add_citation"]()
        opening = self.front.opening[0]
        other = Mock(RuntimeUID="second")
        other.getLocation.return_value = self.file.as_uri()

        def focus(document, moment):
            self.context.getDocument.return_value = document
            self.controller.getModel.return_value = document
            with patch("time.time", return_value=moment):
                self.front.documentEventOccured(SimpleNamespace(Source=document, EventName="OnFocus"))

        focus(other, 2)
        self.menu["insert_for"]("a" * 32, "2100", "2100", "2", opening)
        focus(self.document, 3)
        # A switch after the key press still rules out the delayed insertion.
        self.menu["insert_for"]("b" * 32, "2900", "2900", "2", opening)
        self.edit.assert_not_called()
        self.menu["insert_for"]("c" * 32, "3100", "3100", "2", opening)
        self.edit.assert_called_once_with("insert", "c" * 32, document=self.document, correcting=False, place=None)

    def test_unsaved_opening_cannot_insert_into_another_model(self):
        self.document.hasLocation.return_value = False
        self.document.getLocation.return_value = ""
        self.menu["add_citation"]()
        other = Mock(RuntimeUID="other")
        other.getLocation.return_value = self.file.as_uri()
        self.controller.getModel.return_value = other
        self.context.getDocument.return_value = other
        args = ("a" * 32, "2", "2", "2")
        payload = json.loads(self.launch.call_args.kwargs["input"])
        self.assertIsNone(payload["document"])
        self.menu["insert_for"](*args, payload["token"])
        self.edit.assert_not_called()
        self.context.getDocument.return_value = self.document
        self.controller.getModel.return_value = self.document
        self.menu["insert_for"](*args, payload["token"])
        self.edit.assert_called_once_with("insert", args[0], document=self.document, correcting=False, place=None)

    def test_unsaved_remote_missing_and_conflicting_documents_have_no_scope(self):
        for location in ["", "https://example.org/notes.odt", "file://server/notes.odt",
                         self.file.with_name("Missing.odt").as_uri(), "file:relative.odt"]:
            self.document.getLocation.return_value = location
            self.menu["add_citation"]()
            self.assertEqual(self.launch.call_args.args[0], ["ibis", "libreoffice", "open"])
            self.assertIsNone(json.loads(self.launch.call_args.kwargs["input"])["document"])
        self.document.getLocation.return_value = self.file.as_uri()
        self.launch.reset_mock()
        self.menu["add_citation"].__globals__.update(say=Mock(), WORDS={"open-first": "Choose a document"})
        self.controller.getModel.return_value = Mock(RuntimeUID="another")
        self.launch.reset_mock()
        with patch.dict(self.menu["add_citation"].__globals__, WORDS={"open-first": "Open first"}, say=Mock()):
            self.menu["add_citation"]()
        self.launch.assert_not_called()
        self.assertIsNone(self.front.opening)
        self.edit.return_value = {"document": self.document.RuntimeUID}
        with patch.dict(self.menu["change_citation"].__globals__, WORDS={"open-first": "Open first"}, say=Mock()):
            self.menu["change_citation"]()
        self.launch.assert_not_called()


class WriterAdapterTest(unittest.TestCase):
    def setUp(self):
        self.document = MagicMock(RecordChanges=True)
        self.view = self.document.getCurrentController().getViewCursor()
        self.story = self.document.getText()
        self.view.getText.return_value = self.story
        self.view.getStart.return_value = 2
        self.view.getEnd.return_value = 5
        self.story.compareRegionStarts.side_effect = lambda left, right: left - right
        self.writer = Writer(self.document, live=True)
        # Looking over a mock document never ends.
        self.enterContext(patch("ibis_writer.every_paragraph", return_value=[]))
        self.writer.place = Mock(return_value="b1")
        self.writer.way = Mock(return_value=([(self.writer.body, 2)], False))
        self.document.isReadonly.return_value = False
        self.writer.read()

    def checked_fields(self, *rows):
        def read():
            self.writer.look_over()
            return rows
        self.writer.fields = Mock(side_effect=read)
        self.writer.read()
        self.writer.fields.reset_mock()

    def test_a_link_or_tracked_deletion_blocks_the_same_text_even_during_an_edit(self):
        name = "ZOTERO_ITEM CSL_CITATION {} RND1"
        marks = self.document.getReferenceMarks()
        marks.getElementNames.return_value = [name]
        marks.getByName.return_value.getAnchor.return_value.String = "(Vale)"
        self.writer.way.return_value = ([(self.story, 1)], False)
        paragraph = SimpleNamespace(TextSection=None, DocumentIndex=None)
        mark = SimpleNamespace(Name=name)
        start, end = [SimpleNamespace(TextPortionType="ReferenceMark", String="", IsStart=flag, ReferenceMark=mark)
                      for flag in (True, False)]
        text = SimpleNamespace(TextPortionType="Text", String="(Vale)", CharWeight=100,
                               HyperLinkURL="", CharHidden=False)
        deletion = SimpleNamespace(TextPortionType="Redline", String="", RedlineType="Delete",
                                   IsStart=True, RedlineIdentifier="gone")
        with patch("ibis_writer.every_paragraph", return_value=[paragraph]), patch("ibis_writer.iterate") as portions:
            for deleted in (True, False):
                self.writer.survey = None
                text.HyperLinkURL = ""
                portions.return_value = [start, text, end]
                self.writer.read()
                if deleted:
                    portions.return_value = [deletion, start, text, end]
                else:
                    text.HyperLinkURL = "https://example.org/author"
                with self.assertRaisesRegex(WriterError, "field-changed"):
                    self.writer.check()
                field = self.writer.read()["fields"][0]
                self.assertTrue(field["held"])
                self.assertEqual(field.get("move_only", False), deleted)

    def test_bold_follows_the_author_across_a_prefix_but_not_a_replacement(self):
        cursor = Mock()
        with patch("ibis_writer.part") as part:
            for text in ("(see Vale, 2024)", "(Hale, 2024)"):
                cursor.String = text
                restore_weight(cursor, "(Vale, 2024)", [(1, "Vale", 150)])
            part.assert_called_once_with(cursor.getText(), cursor.getStart(), 5, 4)
            self.assertEqual(part.return_value.CharWeight, 150)

    def test_a_changed_paragraph_never_gets_the_reviewed_link(self):
        self.checked_fields()
        self.writer.links = (["typed-0"], [(0, "(Fen, 2021)", 0)], ["(Fen, 2021)"], [])
        self.writer.texts = Mock(return_value=["Other words (Fen, 2021)"])
        self.writer.attach = Mock()
        with self.assertRaisesRegex(WriterError, "typed-changed"):
            self.writer.apply(None, [{"id": "typed-0", "code": "ZOTERO_ITEM CSL_CITATION {}"}])
        self.writer.attach.assert_not_called()

    def test_rejected_revision_prevents_an_earlier_mark_from_being_trimmed(self):
        self.checked_fields(({"id": "b1", "code": "old"}, Mock()),
                            ({"id": "b2", "code": "held", "move_only": True}, Mock()))
        self.writer.trim = Mock()
        with self.assertRaisesRegex(WriterError, "kept-held"):
            self.writer.apply(None, [{"id": "b1", "expect": "old", "code": "new"},
                                     {"id": "b2", "expect": "held", "code": "changed"}])
        self.writer.trim.assert_not_called()

    def test_apply_uses_the_marks_it_checked_and_only_trims_the_edit(self):
        old, new = Mock(), Mock()
        self.checked_fields(({"id": "b1", "code": "old"}, old), ({"id": "b2", "code": "new"}, new))
        self.writer.trim = Mock(return_value=new)
        self.writer.write = Mock()
        self.writer.apply(None, [{"id": "b2", "expect": "new", "code": "changed"}])
        self.writer.fields.assert_called_once_with()
        self.writer.trim.assert_called_once_with({"id": "b2", "code": "new"}, new)

    def test_only_a_cursor_in_a_citation_or_one_selected_whole_is_on_it(self):
        field = {"id": "b1", "code": "ZOTERO_ITEM CSL_CITATION {} RND1"}
        mark = SimpleNamespace(getAnchor=lambda: SimpleNamespace(start=10, end=20))
        self.writer.fields = Mock(return_value=[(field, mark)])
        self.writer.look_over = Mock()
        self.writer.still = MagicMock()
        order = lambda left, right: (left < right) - (left > right)  # noqa: E731
        self.story.compareRegionStarts.side_effect = lambda outer, inner: order(outer.start, inner.start)
        self.story.compareRegionEnds.side_effect = lambda outer, inner: order(outer.end, inner.end)

        def on(start, end, own=20):
            self.writer.span = Mock(return_value=SimpleNamespace(start=10, end=own))
            # As in Writer, the cursor for a new field is only the selection's end.
            cursor = SimpleNamespace(start=end, end=end, isCollapsed=lambda: cursor.start == cursor.end)

            def go(place, expand):
                cursor.start, cursor.end = cursor.start if expand else place, place

            cursor.gotoRange = go
            self.writer.selection = (self.story, start, end)
            self.writer.cursor = Mock(return_value=cursor)
            return self.writer.on_citation()

        self.assertTrue(on(11, 11) and on(12, 15) and on(10, 20))
        # At its edges, over an edge, in words typed at its end, and somewhere else.
        for place in ((10, 10), (20, 20), (5, 15), (10, 15), (30, 30)):
            self.assertFalse(on(*place), place)
        self.assertFalse(on(18, 18, own=16))
        # Pasted from Word it is still a field of Word, and another field is none.
        field["code"] = " ADDIN ZOTERO_ITEM CSL_CITATION {} "
        self.assertTrue(on(12, 15))
        field["code"] = " ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY "
        self.assertFalse(on(12, 15))
        self.writer.cursor = Mock(side_effect=WriterError("selection"))
        self.assertFalse(self.writer.on_citation())

    def test_cursor_follows_the_attached_mark_even_when_names_repeat(self):
        old, new = Mock(), Mock()
        self.writer.pending = ("pending", False, False)
        self.writer.place.return_value = ({"id": "b1", "code": "pending"}, old)
        self.checked_fields()
        self.writer.insertion = Mock()
        self.writer.write = Mock(return_value=new)
        self.writer.apply(None, [{"id": "pending", "expect": "pending", "code": "repeated"}])
        self.writer.fields.assert_called_once_with()
        self.view.gotoRange.assert_called_once_with(new.getAnchor().getEnd(), False)

    def test_undo_can_repeat_one_mark_but_two_distinct_marks_cannot_share_a_name(self):
        name = "ZOTERO_ITEM CSL_CITATION {} RND1"
        marks = self.document.getReferenceMarks()
        marks.getElementNames.return_value = [name, name]
        marks.getCount.return_value = 2
        first = marks.getByName.return_value
        first.Name = name
        self.writer.way.return_value = ([(self.story, 1)], False)
        first.getAnchor().String = "Island"
        self.writer.survey.held = {}
        self.writer.survey.more, self.writer.survey.grown = set(), {}
        marks.getByIndex.return_value = first
        self.assertEqual(len(self.writer.read()["fields"]), 1)
        second = MagicMock(Name=name)
        second.getAnchor().String = "River"
        marks.getByIndex.side_effect = [first, second]
        with self.assertRaisesRegex(WriterError, "field-changed"):
            self.writer.beside()

    def test_refresh_and_bibliography_show_the_engine_message(self):
        words = {"step-refresh": "Refresh", "step-bibliography": "Bibliography", "failed": "Failure"}
        build = SimpleNamespace(IBIS="ibis", WORDS=words, MAX_FRAME=MAX_FRAME)
        with patch.dict(sys.modules, ibis_build=build):
            menu = runpy.run_path(str(python / "ibis.py"))
        for action in ("refresh", "add_bibliography"):
            with self.subTest(action=action):
                say = Mock()
                with patch.dict(menu["edit"].__globals__, writer_document=Mock(), ibis_command=Mock(),
                                working=MagicMock(), Writer=MagicMock(), from_word=Mock(return_value=False),
                                remember=Mock(), say=say, run=Mock(return_value=(None, {"message": "Lab Notes"}))):
                    menu[action]()
                say.assert_called_once_with("Lab Notes")

    def test_document_closed_during_insert_has_no_window_for_a_message(self):
        from com.sun.star.lang import DisposedException
        build = SimpleNamespace(IBIS="ibis", WORDS={"step-insert": "Insert"}, MAX_FRAME=MAX_FRAME)
        with patch.dict(sys.modules, ibis_build=build):
            edit = runpy.run_path(str(python / "ibis.py"))["edit"]
        say = Mock()
        with patch.dict(edit.__globals__, writer_document=Mock(), ibis_command=Mock(),
                        working=MagicMock(), Writer=MagicMock(), from_word=Mock(return_value=False),
                        remember=Mock(side_effect=DisposedException()), say=say,
                        run=Mock(return_value=(None, "unfinished"))):
            self.assertFalse(edit("insert", "a" * 32))
        say.assert_not_called()

    def test_changed_selection_with_same_end_is_refused(self):
        self.view.getStart.return_value = 3
        with self.assertRaisesRegex(WriterError, "^selection$"):
            self.writer.project("Invented", False, False)
        self.writer.place.assert_not_called()
        self.assertTrue(self.document.RecordChanges)

    def test_denied_placement_restores_record_changes(self):
        self.writer.place.side_effect = RuntimeError("write denied")
        self.writer.cursor = Mock(return_value=Mock(TextSection=None))
        projected = self.writer.project("Invented", False, False)
        self.writer.place.assert_not_called()
        with self.assertRaisesRegex(RuntimeError, "^write denied$"):
            self.writer.apply(None, [{"id": "pending", "expect": projected[0]["code"], "code": "new"}])
        self.assertTrue(self.document.RecordChanges)

    def test_undo_brings_back_preferences_that_writer_took_only_a_part_of(self):
        kept = {"ZOTERO_PREF_1": "old", "ZOTERO_PREF_2": "style"}
        self.writer.properties = Mock(
            getPropertySetInfo=lambda: SimpleNamespace(getProperties=lambda: [SimpleNamespace(Name=name) for name in kept]),
            getPropertyValue=kept.get, removeProperty=kept.pop, addProperty=Mock(side_effect=RuntimeError("denied")))
        self.checked_fields()
        with self.assertRaisesRegex(RuntimeError, "^denied$"):
            self.writer.apply([["ZOTERO_PREF_1", "new"]], [])
        self.assertEqual(kept, {})
        self.writer.properties.addProperty = lambda name, _, value: kept.update({name: value})
        self.document.getUndoManager().addUndoAction.call_args.args[0].undo()
        self.assertEqual(kept, {"ZOTERO_PREF_1": "old", "ZOTERO_PREF_2": "style"})


CITATION = {"citationID": "invented", "properties": {}, "schema": "invented", "citationItems": [{
    "id": 1, "uris": ["urn:ibis:invented"], "itemData": {
        "id": 1, "type": "book", "title": "Lanterns", "publisher": "Invented",
        "author": [{"family": "Vale", "given": "Avery"}], "issued": {"date-parts": [["2024"]]}}}]}


def island(n):
    data = deepcopy(CITATION)
    data["citationID"] = f"island{n}"
    item = data["citationItems"][0]
    item["uris"] = [f"urn:ibis:island{n}"]
    item["itemData"]["title"] = f"Island {n}"
    return "ZOTERO_ITEM CSL_CITATION " + json.dumps(data) + f" RNDisland{n}"


def island_style(styles):
    xml = ('<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text">'
           '<info><title>Island Notes</title><id>urn:example:islands</id></info>'
           '<citation><layout><text variable="title"/></layout></citation></style>')
    styles.mkdir(exist_ok=True)
    file = styles / ("custom-" + hashlib.sha256(xml.encode()).hexdigest()[:32] + ".csl")
    file.write_text(xml)
    return file


class WordFileTest(unittest.TestCase):
    def setUp(self):
        build = SimpleNamespace(IBIS="ibis", WORDS={"word-plain": "plain", "word-held": "held"}, MAX_FRAME=MAX_FRAME,
                                FORMATS={"MS Word 2007 XML": "word"})
        with patch.dict(sys.modules, ibis_build=build):
            self.files = runpy.run_path(str(python / "ibis_files.py"))
        self.saved = self.files["saved"]
        self.told = Mock()
        self.saved.__globals__["message_box"] = self.told
        self.folder = Path(self.enterContext(TemporaryDirectory()))

    def save(self, name, content, codes):
        """What the person is told of a saved file, and whether closing still asks to save."""
        path = self.folder / name
        if name.endswith(".docx") and isinstance(content, str):
            with ZipFile(path, "w") as file:
                file.writestr("word/document.xml", content)
        else:
            path.write_bytes(content)
        document = Mock(RuntimeUID=name)
        document.getURL.return_value = path.as_uri()
        lent = [Mock(Parameters=Mock(getByName=Mock(return_value=f" ADDIN {code}"))) for code in codes]
        held = SimpleNamespace(failed=None, left=[], beside=None, writer=SimpleNamespace(lent=lent),
                               give_back=Mock(side_effect=lambda modified: modified))
        self.files["lent"][name] = held
        self.told.reset_mock()
        self.saved(Mock(), document)
        return [call.args[2] for call in self.told.call_args_list], held.give_back.call_args.args[0]

    def test_a_citation_that_came_out_as_plain_text_is_said_after_the_save(self):
        one, two = ('ZOTERO_ITEM CSL_CITATION {"citationID":"%s"}' % name for name in ("one", "two"))
        # Word cuts a long code into pieces.
        live = ('<w:instrText>ADDIN ZOTERO_ITEM CSL_CITATION {"citation</w:instrText><w:instrText>ID":"one"}</w:instrText>'
                '<w:instrText>ADDIN ZOTERO_BIBL</w:instrText>')
        codes = [one, "ZOTERO_BIBL {} CSL_BIBLIOGRAPHY"]
        self.assertEqual(self.save("whole.docx", live, codes), ([], False))
        self.assertEqual(self.save("lost.docx", live, [*codes, two]), (["plain"], True))
        self.assertEqual(self.save("list.docx", live.replace("ZOTERO_BIBL", ""), codes), (["plain"], True))
        rich = rb'{\rtf1 {\*\fldinst ADDIN ZOTERO_ITEM CSL_CITATION \{"citati' + b'\r\nonID":"one"\\}}}'
        self.assertEqual(self.save("whole.rtf", rich, [one]), ([], False))
        self.assertEqual(self.save("lost.rtf", rich, [one, two]), (["plain"], True))
        # Nobody can look into a file with a password, so nothing is said of it.
        self.assertEqual(self.save("locked.docx", b"\xd0\xcf\x11\xe0", [one]), ([], False))


class HelperTest(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(TemporaryDirectory()))
        self.program = folder / "ibis"
        self.program.touch()
        build = SimpleNamespace(IBIS=str(self.program), WORDS={}, MAX_FRAME=MAX_FRAME)
        with patch.dict(sys.modules, ibis_build=build):
            self.session = runpy.run_path(str(python / "pythonpath" / "ibis_session.py"))["run"].__globals__
        self.helper = Mock()
        self.helper.poll.return_value = None
        self.helper.wait.return_value = 0
        self.enterContext(patch("threading.Timer"))
        self.start = self.enterContext(patch("subprocess.Popen", return_value=self.helper))
        self.frames = self.session["frames"]
        self.session["frames"] = lambda stream: iter([{"done": {}}])
        self.writer = MagicMock()
        self.insert()

    def insert(self):
        self.assertIsNone(self.session["run"](self.writer, "insert", "a" * 32)[1])

    def test_refresh_and_restore_use_the_insert_helper_without_its_token(self):
        self.assertIsNone(self.session["run"](self.writer, "refresh")[1])
        self.assertIsNone(self.session["run"](self.writer, "restore")[1])
        self.assertIsNone(self.session["run"](self.writer, "insert", "b" * 32)[1])
        self.start.assert_called_once()
        self.assertEqual(self.start.call_args.args[0], [str(self.program), "libreoffice", "edit"])
        writes = self.helper.stdin.write.call_args_list
        requests = list(self.frames(BytesIO(b"".join(call.args[0] for call in writes))))
        # The picker hears that a citation arrived only once its Undo step is closed.
        self.assertEqual(requests, [{"command": "insert", "token": "a" * 32}, {"closed": True}, {"command": "refresh"},
                                    {"command": "restore"}, {"command": "insert", "token": "b" * 32}, {"closed": True}])

    def test_failed_refresh_retires_the_helper_before_the_next_insert(self):
        fresh = self.start.return_value = Mock()
        self.session["frames"] = self.frames
        self.helper.stdout = BytesIO(b'Content-Length: 22\r\n\r\n{"failed":"read-only"}')
        fresh.stdout = BytesIO(b'Content-Length: 11\r\n\r\n{"done":{}}')
        self.assertEqual(self.session["run"](self.writer, "refresh"), (None, "read-only"))
        self.assertFalse(self.session["idle"])
        self.helper.wait.assert_called_once()
        self.insert()
        self.assertIs(self.session["idle"][0][1], fresh)
        self.assertEqual(self.start.call_count, 2)

    def test_replaced_executable_retires_the_old_process(self):
        fresh = self.start.return_value = Mock()
        replacement = self.program.with_suffix(".new")
        replacement.touch()
        replacement.replace(self.program)
        self.assertIsNone(self.session["run"](self.writer, "refresh")[1])
        self.assertEqual(self.start.call_count, 2)
        self.helper.wait.assert_called_once()
        fresh.stdin.write.assert_called_once()
        self.assertNotIn(b"refresh", b"".join(call.args[0] for call in self.helper.stdin.write.call_args_list))

    def test_removed_executable_leaves_no_idle_process(self):
        self.program.unlink()
        with patch("os.path.isfile", return_value=False):
            self.assertEqual(self.session["run"](self.writer, "insert", "a" * 32)[1], "no-ibis")
        self.assertFalse(self.session["idle"])
        self.helper.wait.assert_called_once()

    def test_save_discards_a_write_without_a_complete_reply(self):
        self.session["frames"] = lambda stream: iter([
            {"action": "read"}, {"action": "write", "prefs": None, "edits": []},
        ])
        self.session["WORDS"]["step-refresh"] = "Refresh"
        step = self.session["Step"] = Mock()
        step.return_value.end.side_effect = lambda failed: failed
        self.writer.read.return_value = {"fields": []}
        self.writer.apply.return_value = []
        self.assertIsNone(self.session["save_plan"](self.writer, "save"))
        step.return_value.end.assert_called_once_with("failed")
        self.assertFalse(self.session["idle"])
        self.helper.wait.assert_called_once()

    def test_save_retries_once_when_the_insert_helper_ends_before_its_first_frame(self):
        fresh = self.start.return_value = Mock()
        self.session["frames"] = Mock(side_effect=[iter([]), iter([{"done": {"written": 1}}])])
        done, failed = self.session["run"](self.writer, "to-word")
        self.assertIsNone(failed)
        self.assertEqual(done["written"], 1)
        self.assertEqual(self.start.call_count, 2)
        self.helper.wait.assert_called_once()
        self.assertEqual(fresh.stdin.write.call_args, self.helper.stdin.write.call_args)

    def test_save_retries_a_truncated_first_frame_only(self):
        self.session["frames"] = self.frames
        for partial in (b"Content-Len", b"Content-Length: 18\r\n\r", b'Content-Length: 18\r\n\r\n{"action":'):
            with self.subTest(partial=partial):
                borrowed = self.session["idle"][0][1]
                borrowed.poll.return_value = None
                borrowed.stdout = BytesIO(partial)
                fresh = self.start.return_value = Mock()
                fresh.stdout = BytesIO(b'Content-Length: 11\r\n\r\n{"done":{}}')
                self.assertEqual(self.session["run"](self.writer, "to-word"), ({"corrected": None, "told": None}, None))
                self.assertIs(self.session["idle"][0][1], fresh)
                self.assertEqual(fresh.stdin.write.call_args, borrowed.stdin.write.call_args)
        self.writer.read.assert_not_called()

    def test_a_retry_that_cannot_claim_the_same_insert_token_is_not_silent(self):
        fresh = self.start.return_value = Mock()
        self.session["frames"] = Mock(side_effect=[iter([]), iter([{"failed": "no-citation"}])])
        self.assertEqual(self.session["run"](self.writer, "insert", "b" * 32), (None, "unfinished"))
        self.assertEqual(fresh.stdin.write.call_args, self.helper.stdin.write.call_args)
        self.writer.project.assert_not_called()

    def test_no_retry_when_the_helper_ends_after_one_frame(self):
        self.check_read_once(b"")

    def test_a_truncated_reply_after_read_does_not_repeat_the_save(self):
        self.check_read_once(b'Content-Length: 11\r\n\r\n{"done"')

    def check_read_once(self, tail):
        self.session["frames"] = self.frames
        self.helper.stdout = BytesIO(b'Content-Length: 17\r\n\r\n{"action":"read"}' + tail)
        self.writer.read.return_value = {}
        self.assertEqual(self.session["run"](self.writer, "to-word"), (None, "failed"))
        self.writer.read.assert_called_once()
        self.start.assert_called_once()
        self.assertFalse(self.session["idle"])

    def test_no_replay_after_a_writer_action(self):
        self.session["frames"] = lambda stream: iter([{"action": "write"}])
        self.helper.stdin.write.side_effect = [None, BrokenPipeError()]
        self.assertEqual(self.session["run"](self.writer, "insert", "a" * 32)[1], "failed")
        self.writer.apply.assert_called_once()
        self.start.assert_called_once()
        self.assertFalse(self.session["idle"])

    def test_finish_bounds_both_waits(self):
        def stuck(timeout=None):
            self.assertIsNotNone(timeout)
            raise subprocess.TimeoutExpired("ibis", timeout)

        self.helper.wait.side_effect = stuck
        self.session["finish"](self.helper)
        self.helper.kill.assert_called_once()
        self.assertEqual(self.helper.wait.call_count, 2)

    def test_office_shutdown_reaps_the_idle_helper(self):
        self.session["watch_front"](MagicMock(), None).disposing(None)
        self.assertFalse(self.session["idle"])
        self.helper.wait.assert_called_once()

    def test_shutdown_during_an_insert_does_not_leave_a_new_idle_process(self):
        front = self.session["watch_front"](MagicMock(), None)

        def frames(stream):
            front.disposing(None)
            yield {"done": {}}

        self.session["frames"] = frames
        self.insert()
        self.assertFalse(self.session["idle"])
        self.helper.wait.assert_called_once()

    def test_save_as_retires_the_writer_opening(self):
        first = SimpleNamespace(RuntimeUID="first")
        front = self.session["watch_front"](MagicMock(), first)
        front.opening = ("a" * 32, "first", {}, False)
        front.documentEventOccured(SimpleNamespace(Source=first, EventName="OnSaveAsDone"))
        self.assertIsNone(front.opening)

    def test_closing_a_document_drops_its_history_only(self):
        import ibis_writer
        front = self.session["watch_front"](MagicMock(), None)
        for uid in ("first", "second"):
            doc = MagicMock(RuntimeUID=uid)
            self.session["once"](doc, "copied")
            self.session["known_marks"][uid] = {b"mark"}
            self.session["listed"][uid] = (b"list", (b"mark",))
            ibis_writer.remember(doc)
        self.addCleanup(ibis_writer.seen.clear)
        front.documentEventOccured(SimpleNamespace(Source=doc, EventName="OnUnload"))
        self.assertEqual(set(ibis_writer.seen), {"first"})
        self.assertEqual(set(self.session["known_marks"]), {"first"})
        self.assertEqual(set(self.session["listed"]), {"first"})
        self.assertEqual(self.session["told"], {("first", "copied")})

    def test_close_during_write_does_not_raise_or_park(self):
        self.writer.apply.return_value = None
        self.session["frames"] = lambda stream: iter([{"action": "write"}, {"done": {}}])
        manager = self.writer.document.getUndoManager()
        manager.leaveUndoContext.side_effect = RuntimeError("closed")
        manager.removeUndoManagerListener.side_effect = RuntimeError("closed")
        self.assertEqual(self.session["run"](self.writer, "insert", "a" * 32)[1], "unfinished")
        self.assertIn(b'{"closed": false}', self.helper.stdin.write.call_args.args[0])
        self.assertFalse(self.session["idle"])


class Stopped(Exception):
    pass


class Paper:
    """A Writer document with two citations, and its Undo. It stops after `left` changes."""

    def __init__(self, left=None):
        self.left = left
        self.prefs = []
        self.fields = [["ZOTERO_ITEM CSL_CITATION " + json.dumps(CITATION).replace("invented\"", f"invented{n}\"", 1)
                        + f" RNDinvented{n}", "", False] for n in range(2)]
        self.steps = []
        self.locked = False

    @contextmanager
    def still(self):
        self.locked = True
        try:
            yield
        finally:
            self.locked = False

    def state(self):
        return json.dumps([self.prefs, self.fields])

    def change(self):
        assert self.locked, "the window holds still while the text changes"
        if self.left == 0:
            raise Stopped
        if self.left is not None:
            self.left -= 1

    def ids(self):
        counts = [0, 0]
        for _, _, noted in self.fields:
            counts[noted] += 1
            yield f"n{counts[1]}.1" if noted else f"b{counts[0]}"

    def read(self):
        return {"properties": self.prefs, "fields": [
            {"id": id, "code": code, "text": text, "note": int(id[1:-2]) if noted else 0}
            for id, (code, text, noted) in zip(self.ids(), self.fields)]}

    def places(self, notes, ids):
        return [{"ids": [id], "before": "d ", "notes_before": 0, "outside": None if notes else " "} for id in ids]

    def convert(self, steps):
        for step in steps:
            self.change()
            id = step["id"] if step["step"] == "to-note" else step["citations"][0]["id"]
            self.fields[list(self.ids()).index(id)][2] = step["step"] == "to-note"

    def apply(self, prefs, edits):
        for edit in edits:
            self.change()
            if not edit["code"]:
                self.fields.pop(list(self.ids()).index(edit["id"]))
            elif edit["id"] == "pending":
                self.fields.append([edit["code"], edit["text"], False])
            else:
                field = self.fields[list(self.ids()).index(edit["id"])]
                field[0] = edit["code"]
                if not edit.get("code_only"):
                    field[1] = edit["text"]
        if prefs is not None:
            self.change()
            self.prefs = prefs
        return []

    # The part of Writer's undo manager a command uses. It keeps no more than
    # the steps it has, so a new one can push out the oldest.
    def getUndoManager(self):
        return self

    def addUndoManagerListener(self, listener):
        self.listener = listener

    def removeUndoManagerListener(self, listener):
        self.listener = None

    def enterUndoContext(self, title):
        self.open = title, self.prefs, json.dumps(self.fields)

    def leaveUndoContext(self):
        _, prefs, fields = self.open
        if [prefs, json.loads(fields)] != [self.prefs, self.fields]:
            self.steps = [*self.steps[1:], self.open]
            self.listener.leftContext(SimpleNamespace(UndoContextDepth=0))

    def undo(self):
        _, self.prefs, fields = self.steps.pop()
        self.fields = json.loads(fields)

    def clearRedo(self):
        pass


@unittest.skipUnless(os.environ.get("IBIS"), "run writer.test.mjs or set IBIS")
class StoppedEditTest(unittest.TestCase):
    """The add-on's own side and the real `ibis`, stopped at every point until it finishes."""

    def setUp(self):
        build = SimpleNamespace(IBIS=os.path.abspath(os.environ["IBIS"]), WORDS={}, MAX_FRAME=MAX_FRAME)
        with patch.dict(sys.modules, ibis_build=build):
            self.addon = runpy.run_path(str(python / "pythonpath" / "ibis_session.py"))["run"].__globals__

        folder = Path(self.enterContext(TemporaryDirectory())).resolve()
        (folder / ".ibis-test-profile").touch(exist_ok=False)
        self.enterContext(patch.dict(os.environ, IBIS_CONFIG_DIR=str(folder), IBIS_TEST_PROFILE="1"))
        profile = "com.ibiscite.ibis.native" if sys.platform == "darwin" else "com.ibiscite.ibis.nightly"
        self.requests = folder / profile / "libreoffice"
        self.requests.mkdir(parents=True, mode=0o700)
        self.styles = folder / "styles"

        self.serial = 0
        self.addCleanup(self.addon["borrow"], None)

    def insert(self, paper, book, style="ieee", refused=False, corrected=None):
        def project(name, footnote, **_):
            return paper.read()["fields"] + [dict(id="pending", code=name, note=int(footnote), text="")]

        writer = Mock(wraps=paper, document=paper, project=project, beside=lambda: [" ", ""], selected=None)
        self.serial += 1
        token = str(self.serial).zfill(32)
        path = self.requests / f"{token}.json"
        path.touch(mode=0o600)
        def reference(item):
            if isinstance(item, str):
                identity = "urn:ibis:" + hashlib.sha256(item.encode()).hexdigest()
                item = {**CITATION["citationItems"][0]["itemData"], "title": item, "id": identity}
            return {"identity": item["id"], "item_data": json.dumps(item)}
        references = list(map(reference, book if isinstance(book, list) else [book]))
        path.write_text(json.dumps({"token": token, "until_ms": int(time.time() * 1000) + 4900,
                                    "citation": {"style": style, "references": references}, "corrected": corrected}))
        _, failed = self.addon["run"](writer, "insert", token)
        # Ibis answers the picker after the add-on has closed the Undo step.
        until = time.monotonic() + 5
        answer = None
        while time.monotonic() < until and (answer is None or "token" in answer):
            time.sleep(0.01)
            with suppress(OSError, ValueError):
                answer = json.loads(path.read_text())
        if refused:
            self.assertIn("Refused", answer)
            return failed
        self.assertIsNone(failed)
        self.assertEqual(answer, "Arrived")

    def test_deleted_citation_returns_a_refusal_to_the_picker(self):
        paper = Paper()
        code, _, _ = paper.fields.pop()
        asked = {"document": "writer", "id": "b2", "code": code, "text": ""}
        corrected = {"asked": asked, "cites": [], "unsorted": False}
        before = paper.state()
        self.assertEqual(self.insert(paper, "Island", refused=True, corrected=corrected), "citation-changed")
        self.assertEqual(paper.state(), before)

    def test_two_windows_never_share_a_busy_pipe(self):
        first, second = Paper(), Paper()
        first.fields.clear()
        second.fields.clear()
        self.insert(first, "Island")
        helper = self.addon["idle"][0][1]
        read = first.read

        def overlap():
            if not second.fields:
                self.insert(second, "Valley")
            return read()

        with patch.object(first, "read", overlap):
            self.insert(first, "Bay")
        self.assertEqual([text for _, text, _ in first.fields], ["[1]", "[2]"])
        self.assertEqual([text for _, text, _ in second.fields], ["[1]"])
        self.assertIn("Valley", second.fields[0][0])
        self.assertEqual(len(self.addon["idle"]), 1)
        self.assertIsNotNone(helper.poll())

    def test_another_window_can_refresh_while_the_style_dialog_is_open(self):
        first, second = Paper(), Paper()
        for paper, book in [(first, "Island"), (second, "Bay")]:
            paper.fields.clear()
            self.insert(paper, book)
        busy = self.addon["idle"][0][1]

        def writer(paper):
            return Mock(wraps=paper, document=paper, selected=None, beside=None, project=None)

        def dialog(selected, **_):
            self.assertFalse(self.addon["idle"])
            self.assertIsNone(self.addon["run"](writer(second), "refresh")[1])
            return selected

        with patch("subprocess.Popen", wraps=subprocess.Popen) as start:
            self.assertIsNone(self.addon["run"](writer(first), "restyle", dialog=dialog)[1])
            start.assert_called_once()
        self.assertIsNotNone(busy.poll())
        self.assertIsNone(self.addon["idle"][0][1].poll())

    def test_insertions_share_one_helper_until_it_stops(self):
        paper = Paper()
        paper.fields.clear()
        with patch("subprocess.Popen", wraps=subprocess.Popen) as start:
            self.insert(paper, "Island 1")
            self.insert(paper, "Island 2")
            self.assertEqual(start.call_count, 1)
            helper = self.addon["idle"][0][1]
            helper.kill()
            helper.wait(timeout=5)
            self.insert(paper, "Island 3")
            self.assertEqual(start.call_count, 2)
            helper = self.addon["idle"][0][1]
            helper.kill()
            helper.wait(timeout=5)
            # The process died just after poll reported it was still running.
            with patch.object(helper, "poll", return_value=None):
                self.insert(paper, "Island 4")
            self.assertEqual(start.call_count, 3)
            self.assertEqual([text for _, text, _ in paper.fields], ["[1]", "[2]", "[3]", "[4]"])
            self.assertEqual(self.addon["run"](MagicMock(), "insert", "0" * 32), (None, "no-citation"))

    def test_warm_insert_after_undo_deletion_and_language_change(self):
        paper = Paper()
        paper.fields.clear()
        self.insert(paper, "Bay")
        helper = self.addon["idle"][0][1]
        self.insert(paper, "Tree")
        paper.undo()
        self.insert(paper, "Tree")
        self.assertEqual([text for _, text, _ in paper.fields], ["[1]", "[2]"])
        paper.fields.pop(0)
        self.insert(paper, "Hill")
        self.assertEqual([text for _, text, _ in paper.fields], ["[1]", "[2]"])
        self.assertIsNone(self.restyle(paper, "apa", language="German (Germany)"))
        self.insert(paper, {"id": "urn:ibis:bay", "type": "book", "title": "Bay", "author": [{"family": "Vale"}]})
        self.assertIn("o. J.", " ".join(paper.fields[-1][1].split()))
        self.assertIs(self.addon["idle"][0][1], helper)

    def test_warm_insert_after_correcting_a_file_switching_libraries_and_removing_a_style(self):
        settings = self.requests.parent / "settings.json"

        def pick(library, title):
            path = self.styles.parent / library
            path.write_text(f"@book{{lee, title={{{title}}}, author={{Lee, Ada}}, year={{2024}}}}")
            settings.write_text(json.dumps({"schema_version": 2, "library": {"bibtex": str(path)}}))
            cite = {"item": {"by": "key", "value": "lee"}}
            params = {"app": "libreoffice", "style": "apa", "fields": [{"id": "one", "set": {"citation": [cite]}}]}
            # A one-request server exits at EOF. A detached daemon could keep
            # writing this test's cache while TemporaryDirectory removes it.
            request = BytesIO()
            self.addon["send"](SimpleNamespace(stdin=request),
                               {"jsonrpc": "2.0", "id": 1, "method": "fields", "params": params})
            output = subprocess.check_output([self.addon["IBIS"], "--app-libraries", "serve", "--stdio"],
                                             input=request.getvalue(), timeout=30)
            reply, = self.addon["frames"](BytesIO(output))
            self.assertNotIn("error", reply)
            code = reply["result"]["edits"][0]["code"]
            return json.loads(code[code.index("{"):code.rindex("}") + 1])["citationItems"][0]["itemData"]

        file = island_style(self.styles)
        first = Paper()
        first.fields.clear()
        self.insert(first, pick("one.bib", "Island"), file.stem)
        helper = self.addon["idle"][0][1]
        second = Paper()
        second.fields.clear()
        self.insert(second, "Bay")
        self.assertEqual(second.fields[0][1], "[1]")
        self.insert(first, pick("one.bib", "New Island"))
        self.assertEqual([text for _, text, _ in first.fields], ["New Island", "New Island"])
        self.insert(first, pick("two.bib", "Far Island"))
        self.assertEqual(first.fields[-1][1], "Far Island")
        self.assertIs(self.addon["idle"][0][1], helper)
        before = first.state()
        file.unlink()
        failed = self.insert(first, "Valley", refused=True)
        self.assertEqual(first.state(), before)
        self.assertIn("Island Notes", failed["message"])

    def test_refresh_names_the_damaged_citation_and_missing_style(self):
        file = island_style(self.styles)
        for style in ("apa", "ieee", "island notes"):
            paper = Paper()
            paper.fields = [[island(n), "", False] for n in range(30)]
            self.assertIsNone(self.restyle(paper, style))
            writer = Mock(wraps=paper, document=paper, selected=None, beside=None, project=None)
            code, text, _ = paper.fields[16]
            self.assertTrue(text)
            if style == "island notes":
                file.unlink()
                self.assertIn("Island Notes", self.addon["run"](writer, "refresh")[1]["message"])
            for broken in (code[:40], "ZOTERO_ITEM CSL_CITATION {} RNDisland16",
                           'ZOTERO_ITEM CSL_CITATION {"citationItems":[{"id":"unknown"}]}',
                           'ZOTERO_ITEM CSL_CITATION {bad}'):
                with self.subTest(style=style, broken=broken):
                    paper.fields[16][0] = broken
                    before = paper.state()
                    _, failed = self.addon["run"](writer, "refresh")
                    failed = failed["message"]
                    self.assertEqual(paper.state(), before)
                    self.assertIn("17", failed)
                    self.assertIn(text, failed)
                    self.assertNotIn("Swap", failed)
                    if style == "island notes":
                        self.assertIn("Island Notes", failed)
                        self.assertIn(".csl", failed)

    def dying(self, answers):
        """`ibis` dies after `answers` messages. How far it is comes too often or not at all to count."""
        def frames(stream, frames=self.addon["frames"]):
            at = 0
            for message in frames(stream):
                if at == answers:
                    raise Stopped
                at += "moved" not in message
                yield message
        return patch.dict(self.addon, frames=frames)

    def take_back(self, paper, answers=None):
        writer = Mock(wraps=paper, document=paper, selected=None, beside=None, project=None)
        with self.dying(answers):
            return self.addon["run"](writer, "undo", title="Undo")[1]

    def restyle(self, paper, style, answers=None, language=None):
        """Restyles; `ibis` dies after `answers` messages. Returns what stopped it."""
        def dialog(styles, selected, languages):
            chosen = next(at for at, name in enumerate(styles) if all(word in name.lower() for word in style.split()))
            if language:
                selected["language"] = languages.index(language)
            return {**selected, "style": chosen}

        # What a restyle never asks for.
        unused = dict.fromkeys(["selected", "beside", "project"])
        writer = Mock(wraps=paper, document=paper, **unused)
        with self.dying(answers):
            return self.addon["run"](writer, "restyle", title="Restyle", dialog=dialog)[1]

    def test_copies_in_caption_and_note_have_independent_undo(self):
        paper = Paper()
        paper.fields.clear()
        self.insert(paper, "Island")
        code, text, _ = paper.fields[0]
        for i in range(2):
            paper.fields.append([code.split(" RND")[0] + f" RNDcopy{i}", text, bool(i)])
        writer = Mock(wraps=paper, document=paper, selected=None, beside=None, project=None)
        self.assertIsNone(self.addon["run"](writer, "refresh")[1])
        def identity(code):
            return json.JSONDecoder().raw_decode(code, code.index("{"))[0]["citationID"]
        self.assertEqual(len({identity(f[0]) for f in paper.fields}), 3)
        before = deepcopy(paper.fields)
        self.assertIsNone(self.restyle(paper, "apa"))
        del paper.fields[1]
        self.assertIsNone(self.addon["run"](writer, "undo", title="Undo")[1])
        self.assertEqual(paper.fields, [before[0], before[2]])

    def test_three_undos_return_the_pair_and_the_original_text(self):
        paper = Paper()
        paper.fields.clear()
        self.insert(paper, "Island")
        def read():
            prefs = "".join(piece[1] for piece in paper.prefs)
            return re.sub(r'<pref name="ibisStep" [^>]*/>', '', prefs), deepcopy(paper.fields)
        one = read()
        self.insert(paper, ["Map", "Bay"])
        self.assertIn("Map", paper.fields[-1][0])
        self.assertIn("Bay", paper.fields[-1][0])
        two = read()
        self.assertIsNone(self.restyle(paper, "apa"))
        three = read()
        self.assertIsNone(self.restyle(paper, "chicago notes"))
        self.assertTrue(all(noted for _, _, noted in paper.fields))
        writer = Mock(wraps=paper, document=paper, selected=None, beside=None, project=None)
        for expected in (three, two, one):
            self.assertIsNone(self.addon["run"](writer, "undo", title="Undo")[1])
            self.assertEqual(read(), expected)

    @unittest.skipUnless(sys.platform == "linux", "starts its own background process beside a Linux socket")
    def test_with_history_off_undo_lasts_until_ibis_closes(self):
        profile = self.requests.parent
        (profile / "settings.json").write_text(json.dumps({"schema_version": 2, "recent_citations": False}))
        runtime = Path(self.enterContext(TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ, XDG_RUNTIME_DIR=str(runtime)))
        ibis = self.addon["IBIS"]
        engine = subprocess.Popen([ibis, "daemon"], stderr=subprocess.DEVNULL)
        self.addCleanup(lambda: (engine.kill(), engine.wait()))
        until = time.monotonic() + 30
        while not list(runtime.rglob("*.sock")) and time.monotonic() < until:
            time.sleep(0.05)
        status = json.loads(subprocess.check_output([ibis, "__daemon_status"], timeout=30))
        self.assertEqual(status["pid"], engine.pid)
        paper = Paper()
        paper.fields.clear()
        before = deepcopy(paper.fields)
        def cite():
            self.insert(paper, "Island")
            self.assertEqual(len(paper.fields), 1)
            # Each command can have a helper of its own, as in Word.
            self.addon["borrow"](None)
            records = [file for file in (profile / "logbook").iterdir() if file.is_file()]
            self.assertTrue(records)
            for file in records:
                self.assertNotIn(b"Island", file.read_bytes())
        cite()
        self.assertIsNone(self.take_back(paper))
        self.assertEqual(paper.fields, before)
        self.addon["borrow"](None)
        cite()
        engine.terminate()
        engine.wait(30)
        cited = deepcopy(paper.fields)
        self.take_back(paper)
        self.assertEqual(paper.fields, cited)

    def assert_whole_or_as_before(self, stop):
        cited = Paper()
        cited.steps = [("Typing", [], "[]")] * 3
        self.assertIsNone(self.restyle(cited, "mla"))
        for at in range(50):
            paper = deepcopy(cited)
            before = paper.state()
            failed = stop(paper, at)
            self.assertFalse(paper.locked)
            if not failed:
                self.assertTrue(all(noted for _, _, noted in paper.fields))
                paper.undo()
                self.assertEqual(paper.state(), before)
                return at
            self.assertEqual((failed, paper.state()), ("failed", before), f"stopped at {at}")
            self.assertEqual(paper.steps, cited.steps[-len(paper.steps):], "the person's own steps stay")
        self.fail("the change never finished")

    def test_a_restyle_that_loses_ibis_at_any_message_is_whole_or_as_before(self):
        messages = self.assert_whole_or_as_before(lambda paper, at: self.restyle(paper, "chicago notes", at))
        self.assertGreater(messages, 6)

    def test_every_command_works_at_once_after_a_restyle_that_lost_ibis(self):
        cited = Paper()
        self.assertIsNone(self.restyle(cited, "mla"))
        before = cited.state()
        for at in range(6, 11):  # From the first change in the document on.
            self.assertEqual((self.restyle(cited, "chicago notes", at), cited.state()), ("failed", before))
            paper = deepcopy(cited)
            self.insert(paper, "Island")
            self.assertIsNone(self.take_back(paper))
            self.assertEqual(len(paper.fields), len(cited.fields))
            self.assertIsNone(self.restyle(paper, "chicago notes"))
            self.assertIsNone(self.take_back(paper))

    def test_an_undo_that_loses_ibis_is_as_before_and_works_at_once(self):
        cited = Paper()
        self.assertIsNone(self.restyle(cited, "mla"))
        old = deepcopy(cited.fields)
        self.assertIsNone(self.restyle(cited, "chicago notes"))
        before = cited.state()
        for at in range(6):  # All but the last word, when Ibis has written it down as done.
            self.assertEqual((self.take_back(cited, at), cited.state()), ("failed", before), f"stopped at {at}")
        self.assertIsNone(self.take_back(cited))
        self.assertEqual(cited.fields, old)

    def test_a_restyle_that_writer_stops_at_any_change_is_whole_or_as_before(self):
        def stop(paper, at):
            paper.left = at
            return self.restyle(paper, "chicago notes")
        changes = self.assert_whole_or_as_before(stop)
        self.assertGreaterEqual(changes, 5)


if __name__ == "__main__":
    # LibreOffice's Python runs in a process of its own, which outlives the one a caller stops.
    faulthandler.dump_traceback_later(110, exit=True)
    unittest.main()
