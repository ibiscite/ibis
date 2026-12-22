# SPDX-License-Identifier: MIT
# Run with a Python that imports UNO.
from pathlib import Path
import sys
import unittest
from unittest.mock import MagicMock, Mock

sys.path.insert(0, str(Path(__file__).parent / "extension" / "python" / "pythonpath"))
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


if __name__ == "__main__":
    unittest.main()
