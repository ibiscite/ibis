"""Large invented libraries are the same everywhere, so timings can be compared."""
from itertools import islice
import unittest

import library


class Library(unittest.TestCase):
    def test_a_smaller_library_starts_a_larger_one(self):
        small = list(library.library(700))
        self.assertEqual(len(small), 700)
        self.assertEqual(small, list(islice(library.library(5000), 700)))

    def test_each_messy_copy_is_new(self):
        entries = list(library.library(700))
        self.assertGreater(sum("messy1-" in entry for entry in entries), 20)
        self.assertGreater(sum("messy2-" in entry for entry in entries), 20)
        self.assertFalse([entry for entry in entries if "Clockwork harbors" in entry])


if __name__ == "__main__":
    unittest.main()
