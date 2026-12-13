"""Synthetic lines matching tools/bench/src/stress/{phase,animation,shell,firefox}.rs."""

import tempfile
import unittest
from pathlib import Path

from stress_coverage import check_coverage

MIXED = """| trial | sent | dispatched | changed | reversals | late | p50 ms | p99 ms | coverage |
| cursor A/B | 48 | 48 | 48 | 47/47 | 1 | 0.24 | 20.25 | complete |
| focus A/B | 12 | 12 | 12 | 11/11 | 0 | 0.14 | 0.49 | complete |
| workspace | 6 | 6 | 6 | 5/5 | 0 | 1.15 | 4.12 | complete |
Dashboard opened and dismissed. Focus restoration: confirmed.
Super+W cycled occupied workspaces and released Super.
Dock preview opened and a live image was hovered.
Animation coverage confirmed. Overlapping motion in 41/50 input intervals.
Headless frames by frame_ns. Compose misses measure budget overruns. Input-to-present unavailable.
"""
FIREFOX = """Confirmed Firefox PID 740 and Task Manager PID 741.
Exact pair and pointer transitions confirmed.
"""


class Coverage(unittest.TestCase):
    def validate(self, mixed=MIXED, firefox=FIREFOX):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            (folder / "stress.md").write_text(mixed)
            (folder / "firefox-focus.md").write_text(firefox)
            check_coverage(folder)

    def test_slow_but_observed(self):
        self.validate()

    def test_warnings(self):
        for line in (
            "WARNING: incomplete coverage (2 overwritten trace entries). Counts are observations only.",
            "WARNING: frame coverage mismatch (1 rows, 2 output-frame events).",
            "Frame evidence unavailable (frames.jsonl: no recorded frames)",
            "WARNING: 2 fillers had no keyboard enter before the workspace boundary. Placement unconfirmed.",
        ):
            with self.subTest(line=line), self.assertRaises(ValueError):
                self.validate(MIXED + line)

    def test_partial(self):
        for old, new in (
            (
                "Animation coverage confirmed.",
                "Animation coverage incomplete (WM motion during idle).",
            ),
            ("41/50", "18/26"),
            ("| complete |", "| incomplete focus |"),
            ("47/47", "35/47"),
            ("| cursor A/B |", "| missing |"),
            ("| workspace | 6 |", "| workspace | 0 |"),
            ("Focus restoration: confirmed.", "Focus restoration: incomplete."),
            (
                "Dock preview opened and a live image was hovered.",
                "Dock preview skipped (no visible running tile).",
            ),
        ):
            with self.subTest(old=old), self.assertRaises(ValueError):
                self.validate(MIXED.replace(old, new))

    def test_partial_firefox(self):
        for firefox in (
            "",
            "INCOMPLETE Firefox and Task Manager trial. Current stage: launch and map.",
            "Exact pair and pointer transitions confirmed.",
            FIREFOX + "INCOMPLETE Firefox and Task Manager trial: missing.",
        ):
            with self.subTest(firefox=firefox), self.assertRaises(ValueError):
                self.validate(firefox=firefox)


if __name__ == "__main__":
    unittest.main()
