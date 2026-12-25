# SPDX-License-Identifier: MIT
# Run with a Python that imports UNO.
from contextlib import contextmanager
from copy import deepcopy
import faulthandler
import json
import os
from pathlib import Path
import runpy
import sys
from types import SimpleNamespace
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

    def test_refresh_and_bibliography_show_the_missing_style(self):
        words = {"step-refresh": "Refresh", "step-bibliography": "Bibliography",
                 "refusal-unknown-style": "Add the file in Settings › Citing."}
        build = SimpleNamespace(IBIS="ibis", WORDS=words, MAX_FRAME=64 << 20)
        with patch.dict(sys.modules, ibis_build=build):
            menu = runpy.run_path(str(python / "ibis.py"))
        for action in ("refresh", "add_bibliography"):
            with self.subTest(action=action):
                say = Mock()
                with patch.dict(menu["edit"].__globals__, writer_document=Mock(), ibis_command=Mock(),
                                working=MagicMock(), Writer=MagicMock(), from_word=Mock(return_value=False),
                                remember=Mock(), say=say, run=Mock(return_value=(None, "refusal-unknown-style:Lab Notes"))):
                    menu[action]()
                say.assert_called_once_with("Lab Notes\nAdd the file in Settings › Citing.")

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
        unused = dict.fromkeys(["selected", "preceding", "following", "placeholder", "remove", "after"])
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
