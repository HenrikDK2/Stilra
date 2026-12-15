"""Timing must expose costs without changing proof results or revealing inputs."""

import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from package_source_assertions import check_identities, materialize
from package_source_fixtures import clone_tree, replace, source_entries, unlisted_dependency
import package_source_timing as timing


class Output(io.StringIO):
    def __init__(self):
        super().__init__()
        self.flushes = 0

    def flush(self):
        self.flushes += 1
        super().flush()

    def rows(self):
        return [
            json.loads(line.removeprefix("package-source-timing: "))
            for line in self.getvalue().splitlines()
        ]


class FixtureTests(unittest.TestCase):
    def test_inventory_rejects_missing_and_unreviewed_packages(self):
        for names in (timing.PACKAGES - {"files"}, timing.PACKAGES | {"unexpected"}):
            result = {"success": True, "value": {"packages": dict.fromkeys(names)}}
            with self.assertRaisesRegex(AssertionError, "component inventory changed"):
                check_identities({"baseline": result})

    def test_clones_keep_links_and_isolate_replacements(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory) / "base"
            (base / "nested").mkdir(parents=True)
            source = base / "nested/script"
            source.write_bytes(b"original")
            source.chmod(0o755)
            (base / "alias").symlink_to("nested")
            (base / "dangling").symlink_to("missing")
            entries = list(source_entries(base))
            first, second = base.parent / "first", base.parent / "second"
            clone_tree(entries, first, writable=False)
            clone_tree(entries, second, writable=False)
            self.assertTrue((first / "nested/script").samefile(source))
            replace(first / "nested/script", b"edited")
            self.assertEqual((first / "nested/script").read_bytes(), b"edited")
            for root in [base, second]:
                script = root / "nested/script"
                self.assertEqual(script.read_bytes(), b"original")
                self.assertEqual(script.stat().st_mode & 0o777, 0o755)
                self.assertEqual((root / "alias").readlink(), Path("nested"))
                self.assertEqual((root / "dangling").readlink(), Path("missing"))

    def test_unlisted_dependency_rejects_an_existing_crate_before_writing(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory) / "base"
            manifest = base / "nix/unlisted-crate/Cargo.toml"
            manifest.parent.mkdir(parents=True)
            manifest.write_bytes(b"existing")
            target = base.parent / "case"
            clone_tree(source_entries(base), target, writable=False)
            with self.assertRaises(FileExistsError):
                unlisted_dependency(target)
            self.assertEqual(manifest.read_bytes(), b"existing")

    def test_graph_copy_is_writable_and_independent(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory) / "base"
            (base / "nested").mkdir(parents=True)
            source = base / "nested/script"
            source.write_bytes(b"original")
            source.chmod(0o555)
            (base / "link").symlink_to("nested/script")
            target = base.parent / "graph"
            materialize(base, target)
            script = target / "nested/script"
            self.assertFalse(script.samefile(source))
            self.assertEqual(script.stat().st_mode & 0o777, 0o755)
            self.assertEqual((target / "nested").stat().st_mode & 0o777, 0o755)
            self.assertEqual((target / "link").readlink(), Path("nested/script"))
            script.write_bytes(b"patched")
            self.assertEqual(source.read_bytes(), b"original")
            self.assertEqual(source.stat().st_mode & 0o777, 0o555)


class TimingTests(unittest.TestCase):
    def tearDown(self):
        self.assertEqual(timing.ACTIVE, [])

    def test_success_flushes_numeric_duration_and_fixed_fields(self):
        output = Output()
        with (
            contextlib.redirect_stdout(output),
            patch.object(timing.time, "monotonic_ns", side_effect=[100, 2_000_000_100]),
        ):
            with timing.phase("materialize", "files"):
                pass
        self.assertEqual(output.flushes, 1)
        self.assertEqual(
            output.rows(),
            [
                {
                    "phase": "materialize",
                    "component": "files",
                    "parent": None,
                    "includes_children": False,
                    "seconds": 2.0,
                    "success": True,
                }
            ],
        )

    def test_nested_failure_keeps_exception_and_marks_inclusive_parent(self):
        original = RuntimeError("private failure detail")
        output = Output()
        with contextlib.redirect_stdout(output), self.assertRaises(RuntimeError) as caught:
            with timing.phase("cargo-graphs"):
                with timing.phase("source-bytes", "panel"):
                    raise original
        self.assertIs(caught.exception, original)
        child, parent = output.rows()
        self.assertFalse(child["success"] or parent["success"])
        self.assertEqual(child["parent"], "cargo-graphs")
        self.assertFalse(child["includes_children"])
        self.assertIsNone(parent["parent"])
        self.assertTrue(parent["includes_children"])
        self.assertGreaterEqual(parent["seconds"], child["seconds"])
        self.assertEqual(output.flushes, 2)
        self.assertNotIn("private failure detail", output.getvalue())

    def test_system_exit_keeps_status_and_emits_failure(self):
        output = Output()
        with contextlib.redirect_stdout(output), self.assertRaises(SystemExit) as caught:
            with timing.phase("identity-evaluation"):
                raise SystemExit(23)
        self.assertEqual(caught.exception.code, 23)
        self.assertFalse(output.rows()[0]["success"])

    def test_failed_output_cannot_replace_check_failure_or_leave_a_parent(self):
        original = AssertionError("the original proof failed")
        with patch("builtins.print", side_effect=BrokenPipeError("closed consumer")):
            with self.assertRaises(AssertionError) as caught:
                with timing.phase("metadata", "files"):
                    raise original
        self.assertIs(caught.exception, original)
        output = Output()
        with contextlib.redirect_stdout(output), timing.phase("snapshot"):
            pass
        self.assertIsNone(output.rows()[0]["parent"])

    def test_closed_output_cannot_fail_a_passing_check(self):
        closed = io.StringIO()
        closed.close()
        with contextlib.redirect_stdout(closed), timing.phase("cases"):
            result = 42
        self.assertEqual(result, 42)

    def test_unavailable_clock_cannot_prevent_the_check(self):
        output = Output()
        with (
            patch.object(timing.time, "monotonic_ns", side_effect=OSError("no clock")),
            contextlib.redirect_stdout(output),
            timing.phase("identity-assertions"),
        ):
            result = 42
        self.assertEqual(result, 42)
        self.assertEqual(output.getvalue(), "")

    def test_unknown_labels_never_expose_arbitrary_data(self):
        output = Output()
        with (
            contextlib.redirect_stdout(output),
            timing.phase("argument=" + "private" * 1000, "environment=private"),
        ):
            pass
        row = output.rows()[0]
        self.assertEqual((row["phase"], row["component"]), ("other", "other"))
        self.assertNotIn("private", output.getvalue())
        self.assertLess(len(output.getvalue()), 300)


if __name__ == "__main__":
    unittest.main()
