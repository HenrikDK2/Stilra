"""Cases for the turn guard."""

import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("turn_guard", Path(__file__).with_name("turn-guard.py"))
tg = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tg)


class Cases(unittest.TestCase):
    def test_batch_size(self):
        self.assertEqual(tg.batch_size({"tool_calls": [1, 2]}), 2)
        self.assertEqual(tg.batch_size({"tool_calls": [1]}), 1)
        self.assertEqual(tg.batch_size({}), 1)

    def test_reset_on_batch(self):
        self.assertEqual(tg.next_count(2, 1), 3)
        self.assertEqual(tg.next_count(5, 2), 0)


if __name__ == "__main__":
    unittest.main()
