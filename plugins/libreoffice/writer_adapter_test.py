# SPDX-License-Identifier: MIT
# Run with a Python that imports UNO.
from io import BytesIO
import json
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
        self.writer.place = Mock(return_value="b1")
        self.document.isReadonly.return_value = False
        self.writer.read()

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

    def cut_off(self, *actions, changes):
        """A restyle whose `ibis` dies after `actions`; `changes` of them reach Undo."""
        build = SimpleNamespace(IBIS=str(Path(__file__).resolve()), WORDS={"failed": "stopped", "step-restyle": "Restyle"}, MAX_FRAME=1 << 20)
        with patch.dict(sys.modules, ibis_build=build):
            addon = runpy.run_path(str(python / "ibis.py"))
        sent = [json.dumps({"action": action}).encode() for action in actions]
        frames = b"".join(b"Content-Length: %d\r\n\r\n%s" % (len(one), one) for one in sent)
        process = Mock(stdin=BytesIO(), stdout=BytesIO(frames), wait=Mock(return_value=1))
        manager = self.document.getUndoManager()
        titles = ["Typing"]
        manager.getAllUndoActionTitles.side_effect = lambda: tuple(titles)
        manager.leaveUndoContext.side_effect = lambda: titles.extend(["Restyle"] * bool(changes))
        writer = Mock(read=Mock(return_value={}), convert=Mock(return_value=None))
        names = addon["edit"].__globals__
        told = Mock()
        with patch.dict(names, writer_document=lambda: self.document, Writer=Mock(return_value=writer), say=told), \
                patch.object(names["subprocess"], "Popen", return_value=process):
            addon["edit"]("restyle")
        told.assert_called_once_with("stopped")
        return manager

    def test_a_restyle_cut_off_partway_goes_back_as_a_whole(self):
        manager = self.cut_off("read", "convert", changes=True)
        manager.undo.assert_called_once_with()
        manager.clearRedo.assert_called_once_with()

    def test_a_restyle_cut_off_before_it_changed_anything_leaves_undo_alone(self):
        for actions in [["read"], ["read", "convert"]]:
            manager = self.cut_off(*actions, changes=False)
            manager.undo.assert_not_called()


if __name__ == "__main__":
    unittest.main()
