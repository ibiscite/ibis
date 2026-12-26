# SPDX-License-Identifier: MIT
# Run with a Python that imports UNO.
from contextlib import contextmanager
from copy import deepcopy
import faulthandler
import hashlib
import json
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

python = Path(__file__).parent / "extension" / "python"
sys.path.insert(0, str(python / "pythonpath"))
from ibis_writer import Writer, WriterError  # noqa: E402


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
        self.writer.survey = SimpleNamespace(word=[], plain=[], tracked=set(), shown={}, commented=set())
        self.writer.place = Mock(return_value="b1")
        self.writer.way = Mock(return_value=([()], False))
        self.document.isReadonly.return_value = False
        self.writer.read()

    def test_apply_uses_the_marks_it_checked_and_only_trims_the_edit(self):
        old, new = Mock(), Mock()
        self.writer.fields = Mock(return_value=[({"id": "b1", "code": "old"}, old),
                                                ({"id": "b2", "code": "new"}, new)])
        self.writer.read()
        self.writer.fields.reset_mock()
        self.writer.trim = Mock(return_value=new)
        self.writer.write = Mock()
        self.writer.apply(None, [{"id": "b2", "expect": "new", "code": "changed"}])
        self.writer.fields.assert_called_once_with()
        self.writer.trim.assert_called_once_with({"id": "b2", "code": "new"}, new)

    def test_cursor_follows_the_new_mark_without_another_survey(self):
        self.writer.fields = Mock(return_value=[])
        marks = self.document.getReferenceMarks()
        self.writer.after("ZOTERO_ITEM CSL_CITATION {} RND1")
        self.writer.fields.assert_not_called()
        self.view.gotoRange.assert_called_once_with(marks.getByName.return_value.getAnchor().getEnd(), False)

    def test_refresh_and_bibliography_show_the_engine_message(self):
        words = {"step-refresh": "Refresh", "step-bibliography": "Bibliography", "failed": "Failure"}
        build = SimpleNamespace(IBIS="ibis", WORDS=words, MAX_FRAME=64 << 20)
        with patch.dict(sys.modules, ibis_build=build):
            menu = runpy.run_path(str(python / "ibis.py"))
        for action in ("refresh", "add_bibliography"):
            with self.subTest(action=action):
                say = Mock()
                with patch.dict(menu["edit"].__globals__, writer_document=Mock(), ibis_command=Mock(),
                                working=MagicMock(), Writer=MagicMock(), from_word=Mock(return_value=False),
                                remember=Mock(), say=say, run=Mock(return_value=(None, "message:Lab Notes"))):
                    menu[action]()
                say.assert_called_once_with("Lab Notes")

    def test_changed_selection_with_same_end_is_refused(self):
        self.view.getStart.return_value = 3
        with self.assertRaisesRegex(WriterError, "^selection$"):
            self.writer.placeholder("Invented", False, False)
        self.writer.place.assert_not_called()
        self.assertTrue(self.document.RecordChanges)

    def test_denied_placement_restores_record_changes(self):
        self.writer.place.side_effect = RuntimeError("write denied")
        with self.assertRaisesRegex(RuntimeError, "^write denied$"):
            self.writer.placeholder("Invented", False, False)
        self.assertTrue(self.document.RecordChanges)

    def test_undo_brings_back_preferences_that_writer_took_only_a_part_of(self):
        kept = {"ZOTERO_PREF_1": "old", "ZOTERO_PREF_2": "style"}
        self.writer.properties = Mock(
            getPropertySetInfo=lambda: SimpleNamespace(getProperties=lambda: [SimpleNamespace(Name=name) for name in kept]),
            getPropertyValue=kept.get, removeProperty=kept.pop, addProperty=Mock(side_effect=RuntimeError("denied")))
        self.writer.fields = Mock(return_value=[])
        self.writer.read()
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


def island_style(styles):
    xml = ('<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text">'
           '<info><title>Island Notes</title><id>urn:example:islands</id></info>'
           '<citation><layout><text variable="title"/></layout></citation></style>')
    styles.mkdir(exist_ok=True)
    file = styles / ("custom-" + hashlib.sha256(xml.encode()).hexdigest()[:32] + ".csl")
    file.write_text(xml)
    return file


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
            self.fields[list(self.ids()).index(edit["id"])][:2] = edit["code"], edit["text"]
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
        build = SimpleNamespace(IBIS=os.path.abspath(os.environ["IBIS"]), WORDS={}, MAX_FRAME=64 << 20)
        with patch.dict(sys.modules, ibis_build=build):
            self.addon = runpy.run_path(str(python / "pythonpath" / "ibis_session.py"))["run"].__globals__

        folder = Path(self.enterContext(TemporaryDirectory())).resolve()
        self.enterContext(patch.dict(os.environ, IBIS_CONFIG_DIR=str(folder), IBIS_TEST_PROFILE="1"))
        profile = "com.ibiscite.ibis.native" if sys.platform == "darwin" else "com.ibiscite.ibis.nightly"
        self.requests = folder / profile / "libreoffice"
        self.requests.mkdir(parents=True, mode=0o700)
        self.styles = folder / "styles"

    def test_insertions_share_one_helper_until_it_stops(self):
        paper = Paper()
        paper.fields.clear()

        def place(name, **_):
            paper.change()
            paper.fields.append([name + f" RNDnew{len(paper.fields)}", "", False])
            return f"b{len(paper.fields)}"

        writer = Mock(wraps=paper, document=paper, placeholder=place, beside=lambda: [" ", ""],
                      after=lambda code: None, selected=None, remove=None)

        def insert(n):
            token = str(n).zfill(32)
            path = self.requests / f"{token}.json"
            path.touch(mode=0o600)
            data = {**CITATION["citationItems"][0]["itemData"], "title": f"Island {n}"}
            identity = "urn:ibis:" + hashlib.sha256(data["title"].encode()).hexdigest()
            data["id"] = identity
            reference = {"identity": identity, "item_data": json.dumps(data)}
            path.write_text(json.dumps({"token": token, "until_ms": int(time.time() * 1000) + 4900,
                                        "citation": {"style": "ieee", "references": [reference]}}))
            self.assertIsNone(self.addon["run"](writer, "insert", token)[1])
            self.assertEqual(json.loads(path.read_text()), "Arrived")

        with patch("subprocess.Popen", wraps=subprocess.Popen) as start:
            insert(1)
            insert(2)
            self.assertEqual(start.call_count, 1)
            helper = self.addon["idle"][0][1]
            helper.kill()
            helper.wait()
            insert(3)
            self.assertEqual(start.call_count, 2)
            self.assertEqual([text for _, text, _ in paper.fields], ["[1]", "[2]", "[3]"])
            self.assertEqual(self.addon["run"](writer, "insert", "0" * 32), (None, "no-citation"))

    def test_refresh_names_the_damaged_citation_and_missing_style(self):
        file = island_style(self.styles)
        for style in ("apa", "ieee", "island notes"):
            paper = Paper()
            paper.fields.clear()
            for n in range(30):
                data = deepcopy(CITATION)
                data["citationID"] = f"island{n}"
                item = data["citationItems"][0]
                item["uris"] = [f"urn:ibis:island{n}"]
                item["itemData"]["title"] = f"Island {n}"
                paper.fields.append(["ZOTERO_ITEM CSL_CITATION " + json.dumps(data) + f" RNDisland{n}", "", False])
            self.assertIsNone(self.restyle(paper, style))
            writer = Mock(wraps=paper, document=paper, selected=None, beside=None, placeholder=None, remove=None, after=None)
            code, text, _ = paper.fields[16]
            self.assertTrue(text)
            if style == "island notes":
                file.unlink()
                self.assertIn("Island Notes", self.addon["run"](writer, "refresh")[1])
            for broken in (code[:40], "ZOTERO_ITEM CSL_CITATION {} RNDisland16",
                           'ZOTERO_ITEM CSL_CITATION {"citationItems":[{"id":"unknown"}]}',
                           'ZOTERO_ITEM CSL_CITATION {bad}'):
                with self.subTest(style=style, broken=broken):
                    paper.fields[16][0] = broken
                    before = paper.state()
                    _, failed = self.addon["run"](writer, "refresh")
                    self.assertEqual(paper.state(), before)
                    self.assertIn("17", failed)
                    self.assertIn(text, failed)
                    self.assertNotIn("Swap", failed)
                    if style == "island notes":
                        self.assertIn("Island Notes", failed)
                        self.assertIn(".csl", failed)

    def restyle(self, paper, style, answers=None):
        """Restyles; `ibis` dies after `answers` messages. Returns what stopped it."""
        def frames(stream, frames=self.addon["frames"]):
            for at, message in enumerate(frames(stream)):
                if at == answers:
                    raise Stopped
                yield message

        def dialog(styles, selected, **_):
            chosen = next(at for at, name in enumerate(styles) if all(word in name.lower() for word in style.split()))
            return {**selected, "style": chosen}

        # What a restyle never asks for.
        unused = dict.fromkeys(["selected", "beside", "placeholder", "remove", "after"])
        writer = Mock(wraps=paper, document=paper, **unused)
        with patch.dict(self.addon, frames=frames):
            return self.addon["run"](writer, "restyle", title="Restyle", dialog=dialog)[1]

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
