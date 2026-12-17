"""Desktop smoke route and verdict controls."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from de_smoke import CASES, authorized, execute, passed, resolve


class SmokeTests(unittest.TestCase):
    def test_strict_verdict(self):
        success = "test result: ok. 1 passed; 0 failed; 0 ignored;"
        self.assertTrue(passed(0, success))
        self.assertFalse(passed(1, success))
        for output in [
            "",
            success * 2,
            "SKIPPED\n" + success,
            success.replace("1 passed", "0 passed"),
        ]:
            self.assertFalse(passed(0, output))

    def test_catalog_must_authorize_exactly_one_case(self):
        case = {"name": "example", "full_suite_only": False}
        self.assertTrue(authorized([case], "example"))
        for catalog in [[], [case, case], [dict(case, full_suite_only=True)]]:
            self.assertFalse(authorized(catalog, "example"))

    def test_ownership(self):
        with tempfile.TemporaryDirectory() as directory:
            src = Path(directory) / "journey_new.rs"
            src.write_text("fn example() {}")
            target = {"kind": ["test"], "name": src.stem, "src_path": str(src)}
            metadata = {"packages": [{"name": "new", "targets": [target]}]}
            self.assertEqual(
                resolve(metadata, ["example"]), [("example", "new", "journey_new")]
            )
            for bad in [["missing"], ["example", "example"]]:
                with self.assertRaises(ValueError):
                    resolve(metadata, bad)
            metadata["packages"].append({"name": "duplicate", "targets": [target]})
            with self.assertRaisesRegex(ValueError, "ambiguous"):
                resolve(metadata, ["example"])

    def test_reuse_catalog_and_continue_after_failure(self):
        plan = [(case, "foo", "journey_new") for case in ("first", "second")]
        calls = []

        def capture(command, _log):
            self.assertEqual(command[:2], ["tools/scripts/dev/sandbox", "env"])
            self.assertEqual(
                command[-4:], ["--", "--exact", "--nocapture", "--test-threads=1"]
            )
            calls.append(command[-5])
            if calls[-1] == "journey_catalog":
                value = next(
                    arg for arg in command if arg.startswith("STILRA_JOURNEY_CATALOG=")
                )
                path = Path(value.split("=", 1)[1]).relative_to("/workspace")
                path.write_text(
                    "\n".join(
                        json.dumps({"name": name, "full_suite_only": False})
                        for name, _, _ in plan
                    )
                )
            return calls[-1] != "first"

        with tempfile.TemporaryDirectory() as folder:
            mesa = Path(folder)
            icd = mesa / "share/vulkan/icd.d/lvp_icd.json"
            icd.parent.mkdir(parents=True)
            icd.touch()
            with (
                patch.dict("os.environ", WM_APPS_MESA=folder),
                patch("de_smoke.subprocess.run") as build,
                patch("de_smoke.run", capture),
                self.assertRaisesRegex(SystemExit, "cases: first$"),
            ):
                execute(plan, mesa / "logs")
            build.assert_called_once()
            self.assertEqual(calls, ["journey_catalog", "first", "second"])

    def test_trigger_coverage(self):
        workflow = Path(".github/workflows/de-reliability.yml").read_text()
        # Staging pushes run every path except documentation: no source folder may be ignored.
        routes = workflow.split("  push:\n", 1)[1].split("\nconcurrency:", 1)[0]
        self.assertIn("    branches: [staging]", routes.splitlines())
        ignored = [
            line.strip()[2:].strip("'")
            for line in routes.split("paths-ignore:\n", 1)[1].splitlines()
            if line.strip().startswith("- ")
        ]
        self.assertTrue(ignored)
        self.assertTrue(all(i.endswith(".md") for i in ignored), ignored)
        self.assertIn("files_frost", CASES)
        self.assertIn("python3 tools/scripts/checks/de_smoke.py", workflow)
        self.assertIn("python3 nix/tests/package_scope.py", workflow)
        self.assertEqual(len(CASES), len(set(CASES)))


if __name__ == "__main__":
    unittest.main()
