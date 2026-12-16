"""Exercise guest batch evidence selection and failure timing without a VM."""

import importlib
import json
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, sys.argv.pop())
stress = importlib.import_module("stress")
stress_timing = importlib.import_module("stress_timing")


class GuestEvidence(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.directory = self.root / "HEAD-revision-unique"
        self.directory.mkdir()

    def save_phases(self, runs=2):
        phases = [("prepare", None)]
        for index in range(1, runs + 1):
            phases.extend(
                (name, index) for name in ("invoke", "verify-source", "collect")
            )
        phases.extend((name, None) for name in ("archive", "cleanup"))
        rows = [
            {
                "schema_version": 1,
                "clock": "monotonic-duration",
                "manifest": f"{self.directory.name}/manifest.json",
                "phase": name,
                "run_index": index,
                "seconds": 0.125,
                "success": True,
            }
            for name, index in phases
        ]
        path = self.directory.with_suffix(".timings.jsonl")
        path.write_text("\n".join(json.dumps(row) for row in rows) + "\n")
        return path, rows

    def save_batch(self, corrupt_second=False):
        workloads = [stress.WORKLOAD, stress.HIDDEN_WORKLOAD]
        plans = [{"recipe": "bench-stress", "args": args} for args in workloads]
        manifest = {
            "schema_version": 2,
            "requested_ref": "HEAD",
            "resolved_revision": "revision",
            "profile": "release",
            "state": "complete",
            "error": None,
            "runs_requested": 2,
            "runs_per_workload": 1,
            "workload": None,
            "workloads": plans,
            "worktree": str(self.root / "removed-worktree"),
            "worktree_cached": False,
            "runs": [
                {"index": index, "workload_index": index, "workload": plan}
                for index, plan in enumerate(plans, 1)
            ],
        }
        paths = []
        for index in (1, 2):
            path = self.directory / f"run-{index:03}/evidence"
            path.parent.mkdir()
            path.write_text(f"independent workload {index}")
            paths.append(path)
        text = json.dumps(manifest)
        (self.directory / "manifest.json").write_text(text)
        with zipfile.ZipFile(self.directory.with_suffix(".zip"), "w") as archive:
            archive.writestr(f"{self.directory.name}/manifest.json", text)
            for index, path in enumerate(paths):
                payload = (
                    "stale first workload"
                    if corrupt_second and index == 1
                    else path.read_text()
                )
                archive.writestr(
                    f"{self.directory.name}/{path.relative_to(self.directory)}", payload
                )
        self.save_phases()
        return workloads, paths

    def test_batch_verifies_both_workloads_and_independent_archive_members(self):
        workloads, paths = self.save_batch()
        with patch.object(
            stress, "verify_run", side_effect=[[path] for path in paths]
        ) as verify:
            stress.verify(self.directory, "HEAD", "revision", workloads)
        self.assertEqual(verify.call_count, 2)
        self.assertEqual([call.args[3] for call in verify.call_args_list], workloads)
        rows = [
            json.loads(line)
            for line in (self.root / "vm-timings.jsonl").read_text().splitlines()
        ]
        self.assertEqual(
            [row["reference"] for row in rows], ["HEAD:1", "HEAD:2", "HEAD"]
        )

    def test_second_archive_member_must_match_its_own_workload(self):
        workloads, paths = self.save_batch(corrupt_second=True)
        with (
            patch.object(stress, "verify_run", side_effect=[[path] for path in paths]),
            self.assertRaises(AssertionError),
        ):
            stress.verify(self.directory, "HEAD", "revision", workloads)
        row = json.loads((self.root / "vm-timings.jsonl").read_text().splitlines()[-1])
        self.assertEqual(row["phase"], "verify-archive")
        self.assertIs(row["success"], False)

    def test_runner_phases_reject_wrong_run_or_failed_phase(self):
        path, rows = self.save_phases()
        stress_timing.runner_phases(self.directory, 2)
        for key, value in [("run_index", 1), ("success", False), ("seconds", -1)]:
            altered = [dict(row) for row in rows]
            altered[4][key] = value
            path.write_text("\n".join(json.dumps(row) for row in altered))
            with self.assertRaises(AssertionError):
                stress_timing.runner_phases(self.directory, 2)

    def test_legacy_missing_metrics_are_explicit_but_current_metrics_are_required(self):
        self.assertEqual(stress_timing.command_phases(self.directory, False), [])
        with self.assertRaises(AssertionError):
            stress_timing.command_phases(self.directory, True)
        path = self.directory / "logs/command-metrics.jsonl"
        path.parent.mkdir()
        rows = [
            {
                "schema_version": 1,
                "phase": name,
                "wall_seconds": 0.1,
                "exit_code": 0,
                "child_user_seconds": 0.02,
                "child_system_seconds": 0.01,
                "child_peak_rss_kib": 1024,
                "available_cpus": 4,
            }
            for name in ("stress-release-build", "stress-tool-build", "bench-stress")
        ]
        path.write_text("\n".join(json.dumps(row) for row in rows))
        self.assertIn(path, stress_timing.command_phases(self.directory, True))
        path.write_text(json.dumps(rows[-1]))
        self.assertIn(path, stress_timing.command_phases(self.directory, False))
        with self.assertRaises(AssertionError):
            stress_timing.command_phases(self.directory, True)
        rows[1]["exit_code"] = 23
        path.write_text("\n".join(json.dumps(row) for row in rows))
        with self.assertRaises(AssertionError):
            stress_timing.command_phases(self.directory, True)

    def test_timing_write_failure_does_not_replace_workload_failure(self):
        path = self.root / "not-a-directory"
        path.write_text("occupied")
        with (
            self.assertRaisesRegex(RuntimeError, "workload failed"),
            stress_timing.phase(path, "failed"),
        ):
            raise RuntimeError("workload failed")


unittest.main()
