import tempfile
import unittest
from pathlib import Path
from unittest import mock

import opt_verify


class Bisect(unittest.TestCase):
    def test_finds_single_culprit_in_log_n_runs(self):
        names = [f"s{i}" for i in range(16)]
        runs = []

        def fails(subset):
            runs.append(subset)
            return "s11" in subset

        self.assertEqual(opt_verify.bisect(fails, names), ["s11"])
        self.assertLessEqual(len(runs), 8)

    def test_interaction_returns_the_pair_set(self):
        def fails(subset):
            return "a" in subset and "d" in subset

        self.assertEqual(
            opt_verify.bisect(fails, ["a", "b", "c", "d"]), ["a", "b", "c", "d"]
        )


class PixelsApplicable(unittest.TestCase):
    def test_journey_and_docs_paths_are_not_applicable(self):
        self.assertFalse(
            opt_verify.pixels_applicable(
                ["packages/stilra-wm/portal/tests/journey_portal_cast_stream.rs"]
            )
        )
        self.assertFalse(opt_verify.pixels_applicable(["docs/a.md"]))

    def test_wm_sources_and_empty_set_are_applicable(self):
        self.assertTrue(
            opt_verify.pixels_applicable(["packages/stilra-wm/kms/src/timing.rs"])
        )
        self.assertTrue(
            opt_verify.pixels_applicable(
                ["docs/a.md", "packages/stilra-wm/kms/src/timing.rs"]
            )
        )
        self.assertTrue(opt_verify.pixels_applicable([]))


class PixelEnv(unittest.TestCase):
    def test_derives_driver_from_cloud_env(self):
        env = opt_verify.pixel_env(
            {"VK_ADD_DRIVER_FILES": "/x/other.json:/x/lvp_icd.json"}
        )
        self.assertEqual(env["VK_DRIVER_FILES"], "/x/lvp_icd.json")
        self.assertEqual(env["VK_LOADER_LAYERS_DISABLE"], "*")

    def test_keeps_explicit_driver(self):
        env = opt_verify.pixel_env(
            {"VK_DRIVER_FILES": "/y.json", "VK_ADD_DRIVER_FILES": "/x/lvp_icd.json"}
        )
        self.assertEqual(env["VK_DRIVER_FILES"], "/y.json")

    def test_falls_back_to_cloud_image_icd(self):
        with tempfile.TemporaryDirectory() as tmp:
            icd = Path(tmp, "lvp_icd.json")
            icd.write_text("{}")
            with mock.patch.object(opt_verify, "CLOUD_IMAGE_ICDS", (str(icd),)):
                self.assertEqual(opt_verify.pixel_env({})["VK_DRIVER_FILES"], str(icd))


if __name__ == "__main__":
    unittest.main()
