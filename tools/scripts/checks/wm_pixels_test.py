import contextlib
import importlib.util
import io
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

spec = importlib.util.spec_from_file_location(
    "wm_pixels", Path(__file__).with_name("wm-pixels.py")
)
wm_pixels = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wm_pixels)


class FailedRun(unittest.TestCase):
    def test_failed_run_reports_cause_without_case_noise(self):
        def run(folder):
            folder.mkdir()
            raise ValueError("skipped test or Vulkan path")

        env = {"VK_DRIVER_FILES": "/x.json", "VK_LOADER_LAYERS_DISABLE": "*"}
        err = io.StringIO()
        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.dict(os.environ, env),
            mock.patch.object(wm_pixels, "run", run),
            contextlib.redirect_stderr(err),
        ):
            summary, failed = wm_pixels.verify(Path(tmp, "out"))
        self.assertTrue(failed)
        self.assertIn("FAIL", summary)
        lines = err.getvalue().splitlines()
        self.assertEqual(
            lines,
            [
                "run-1: skipped test or Vulkan path",
                "run-2: skipped test or Vulkan path",
            ],
        )


if __name__ == "__main__":
    unittest.main()
