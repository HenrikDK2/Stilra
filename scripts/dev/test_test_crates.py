"""Regression tests for scripts/dev/test-crates.py command construction."""

import importlib.util
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "test_crates", Path(__file__).with_name("test-crates.py")
)
test_crates = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(test_crates)


class NextestCommandTest(unittest.TestCase):
    def build(self, selected):
        return test_crates.nextest_command(selected, [], [], [], "2")

    def test_feature_package_added_for_seek(self):
        command = self.build(["stilra-seek"])
        pairs = [command[i : i + 2] for i in range(len(command))]

        self.assertIn("stilra-sys/virtual-time", command)
        self.assertIn(["-p", "stilra-sys"], pairs)
        self.assertIn("not package(stilra-sys)", command)

    def test_feature_package_selected_is_untouched(self):
        command = self.build(["stilra-sys", "stilra-seek"])

        self.assertEqual(command.count("stilra-sys"), 1)
        self.assertNotIn("-E", command)

    def test_workspace_has_no_extra_filter(self):
        self.assertNotIn("-E", self.build([]))

    def test_no_tests_passes_for_testless_crate(self):
        command = self.build(["stilra-image-viewer"])

        self.assertEqual(command[command.index("--no-tests") + 1], "pass")


if __name__ == "__main__":
    unittest.main()
