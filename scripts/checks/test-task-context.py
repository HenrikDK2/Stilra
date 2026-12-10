#!/usr/bin/env python3
"""Standalone tests; no repository builds, external dependencies or live desktop."""

import contextlib
import copy
import importlib.util
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
SCRIPT = Path(__file__).with_name("task-context.py")
SPEC = importlib.util.spec_from_file_location("task_context", SCRIPT)
TC = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TC)
ROOT = SCRIPT.resolve().parents[2]


def render(entries, ids, known=None):
    out = io.StringIO()

    with contextlib.redirect_stdout(out):
        manifest = TC.show(entries, ids, known)

    return out.getvalue(), manifest


class ContextTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.entries = TC.read_index(ROOT)

    def test_index_coverage_and_no_required_cycles(self):
        self.assertGreaterEqual(TC.check_coverage(ROOT, self.entries), 100)
        self.assertEqual(len(TC.closure(self.entries, self.entries)), len(self.entries))

    def test_files_resize_has_geometry_and_persistence(self):
        out, manifest = render(self.entries, ["files.creation-resizing"])
        self.assertTrue(
            {
                "files.creation-resizing",
                "files.views",
                "files.selection",
                "display.scale",
                "files.config",
                "config.sources",
            }
            <= manifest["contracts"].keys()
        )

        for text in [
            "160–480 logical px",
            "details-widths",
            "Headers and cells share alignment",
            "preserve sort order and preferred widths",
        ]:
            self.assertIn(text, out)

        self.assertNotIn("files.trash", manifest["contracts"])

    def test_sharing_keeps_privacy_and_grants(self):
        out, manifest = render(self.entries, ["capture.sharing"])

        for text in [
            "in-flight pre-lock pixels cannot publish",
            "mode = mask",
            "Revocation".lower(),
            "share-direct",
            "app identity",
        ]:
            self.assertIn(text.casefold(), out.casefold())

        self.assertIn("session.lock", manifest["contracts"])
        self.assertIn("session.restore", manifest["contracts"])
        self.assertNotIn("session.greeter", manifest["contracts"])

    def test_gpu_keeps_identity_clock_loss_and_full_table(self):
        out, manifest = render(self.entries, ["trace.gpu"])

        for text in [
            "gpu-job-submit",
            "gpu-pipeline-cache",
            "process_start_ticks",
            "nonoverlapping uncertainty intervals",
            "lane_exhausted",
        ]:
            self.assertIn(text, out)

        self.assertEqual(set(manifest["contracts"]), {"trace.gpu", "trace.seams", "trace.evidence"})

    def test_duplicate_roots_and_dependencies_emit_once(self):
        out, manifest = render(
            self.entries, ["trace.gpu", "trace.evidence", "trace.gpu", "trace.frames"]
        )
        self.assertEqual(out.count("# Profiler evidence v1"), 1)
        self.assertEqual(out.count("# GPU jobs"), 1)
        self.assertEqual(len(manifest["contracts"]), 4)

    def test_default_reloads_and_retained_manifest_is_explicit(self):
        first, manifest = render(self.entries, ["display.scale"])
        again, _ = render(self.entries, ["display.scale"])
        self.assertEqual(first, again)
        delta, _ = render(self.entries, ["display.scale"], manifest["contracts"])
        self.assertIn("caller asserted retained context", delta)
        self.assertNotIn("Geometry/input use logical units", delta)
        changed = copy.deepcopy(self.entries)
        changed["display.scale"]["body"] += "Test changed contract.\n"
        delta, _ = render(changed, ["display.scale"], manifest["contracts"])
        self.assertIn("Test changed contract.", delta)

    def test_new_required_dependency_invalidates_retained_manifest(self):
        _, manifest = render(self.entries, ["display.scale"])
        changed = copy.deepcopy(self.entries)
        changed["display.scale"]["requires"] = ["desktop.behavior"]
        delta, after = render(changed, ["display.scale"], manifest["contracts"])
        self.assertIn("Geometry/input use logical units", delta)
        self.assertIn("Each workspace tiles", delta)
        self.assertIn("desktop.behavior", after["contracts"])

    def test_lookup_and_pagination_results(self):
        rows = TC.search(ROOT, self.entries, "files column resizing", "spec")
        self.assertTrue(rows[0].startswith("files.creation-resizing |"))
        rows = TC.search(ROOT, self.entries, "details header", "journey")
        self.assertTrue(any("files-trash" in r and "details-header-hover" in r for r in rows))
        rows = TC.search(ROOT, self.entries, "panel-dashboard", "journey")
        self.assertTrue(any("continued" in r for r in rows))
        self.assertTrue(any("calendar and Dashboard" in r for r in rows))
        rows = TC.search(ROOT, self.entries, "pointer feedback", "layout")
        self.assertTrue(any("libs/ > toolkit/ > ui/ >" in r for r in rows))
        rows = TC.search(ROOT, self.entries, "bench_files_ram.py", "layout")
        self.assertTrue(any("scripts/ > bench/ >" in r for r in rows))
        rows = TC.search(ROOT, self.entries, "gpu-job-pass-clock", "trace")
        self.assertTrue(rows[0].startswith("trace.gpu |"))

    def test_fenced_heading_is_not_a_section(self):
        self.assertEqual(
            list(TC.headings(["# A", "```", "# example", "```", "## B"])), [(0, "A"), (4, "B")]
        )

    def test_invalid_index_and_missing_sections_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shutil.copytree(ROOT / "docs", root / "docs")
            index = root / "docs/context-index.json"
            raw = json.loads(index.read_text())

            for field, value in [
                ("heading", "Not a real heading"),
                ("requires", ["missing.id"]),
                ("file", "../AGENTS.md"),
            ]:
                broken = copy.deepcopy(raw)
                broken["contracts"]["display.scale"][field] = value
                index.write_text(json.dumps(broken))

                with self.assertRaises(ValueError):
                    TC.read_index(root)

            broken = copy.deepcopy(raw)
            broken["contracts"]["display.scale"]["requires"] = ["display.outputs"]
            index.write_text(json.dumps(broken))

            with self.assertRaisesRegex(ValueError, "cycle"):
                TC.read_index(root)

            index.write_text(json.dumps(raw))

            with (root / "docs/behavior/behavior-display.md").open("a") as f:
                f.write("\n# New requirement\nMust not be missed.\n")

            with self.assertRaisesRegex(ValueError, "unindexed headings"):
                TC.check_coverage(root, TC.read_index(root))

        with self.assertRaisesRegex(ValueError, "duplicate JSON key"):
            json.loads('{"x":1,"x":2}', object_pairs_hook=TC.unique_keys)

    def cli(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True)

    def test_cli_errors_and_advisory_gates(self):
        self.assertEqual(self.cli("show", "missing.id").returncode, 2)
        self.assertEqual(self.cli("search", "x", "--limit", "0").returncode, 2)
        result = self.cli("gates", "guest", "defect")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("just vm-test", result.stdout)
        self.assertIn("only the intended journey assertion failure", result.stdout)
        self.assertIn("Advisory only", result.stdout)
        result = self.cli("gates", "docs")
        self.assertIn("docs-context.py check", result.stdout)
        self.assertIn("just check-docs", result.stdout)

    def test_manifest_no_overwrite(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "manifest.json"
            result = self.cli("show", "display.scale", "--write-manifest", str(path))
            self.assertEqual(result.returncode, 0, result.stderr)
            before = path.read_bytes()
            self.assertEqual(
                self.cli("show", "display.scale", "--write-manifest", str(path)).returncode, 2
            )
            self.assertEqual(before, path.read_bytes())
            result = self.cli("show", "display.scale", "--known", str(path))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("caller asserted retained context", result.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
