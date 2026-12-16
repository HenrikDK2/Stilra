import unittest

import journey_skips


class Skips(unittest.TestCase):
    def test_counts_marked_lines_only(self):
        text = (
            "ok\njourney-skip: a: needs pipewire: no socket\n"
            "dmabuf skipped\njourney-skip: b: needs udmabuf: no /dev/udmabuf\n"
        )
        found = journey_skips.skips(text)
        self.assertEqual([s["case"] for s in found], ["a", "b"])
        self.assertIn("2 (SKIPPED, not passed)", journey_skips.summary(found))

    def test_none(self):
        self.assertEqual(journey_skips.summary([]), "journey skips: 0")


if __name__ == "__main__":
    unittest.main()
