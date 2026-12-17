import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

# `python3 -I` leaves the script directory off sys.path, so add it explicitly.
sys.path.insert(0, str(Path(__file__).resolve().parent))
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


class TouchedSwitches(unittest.TestCase):
    def test_names_come_from_changed_rust_files_only(self):
        grep = subprocess.CompletedProcess([], 0, 'opt!("a"\nopt_pick!("b"\nopt!("a"\n')
        with (
            mock.patch.object(opt_verify.subprocess, "run", return_value=grep),
            mock.patch.object(Path, "is_file", return_value=True),
        ):
            found = opt_verify.touched_switches(["x.rs", "notes.txt"])
        self.assertEqual(found, ["a", "b"])
        self.assertEqual(opt_verify.touched_switches(["notes.txt"]), [])


class PixelsApplicable(unittest.TestCase):
    def test_journey_and_docs_paths_are_not_applicable(self):
        self.assertFalse(
            opt_verify.pixels_applicable(
                ["packages/stilra-wm/portal/tests/journey_portal_cast_stream.rs"]
            )
        )
        self.assertFalse(opt_verify.pixels_applicable(["README.md"]))

    def test_wm_sources_and_empty_set_are_applicable(self):
        self.assertTrue(
            opt_verify.pixels_applicable(["packages/stilra-wm/kms/src/timing.rs"])
        )
        self.assertTrue(
            opt_verify.pixels_applicable(
                ["README.md", "packages/stilra-wm/kms/src/timing.rs"]
            )
        )
        self.assertFalse(opt_verify.pixels_applicable([]))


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


class ChangedPaths(unittest.TestCase):
    def test_unions_branch_diff_worktree_and_untracked(self):
        answers = {
            ("diff", "--name-only", "origin/dev...HEAD"): ["a.rs"],
            ("diff", "--name-only", "HEAD"): ["b.rs", "a.rs"],
            ("ls-files", "--others", "--exclude-standard"): ["c.py"],
        }
        with mock.patch.object(opt_verify, "git_lines", lambda *a: answers[a]):
            self.assertEqual(opt_verify.changed_paths(), ["a.rs", "b.rs", "c.py"])


class GateOnly(unittest.TestCase):
    def test_gate_without_pick_is_side_effect_only(self):
        grep = 'opt!("madvise-a")\nopt_pick!("blend")\nopt!("blend")\nopt!("other")\n'
        fake = subprocess.CompletedProcess([], 0, stdout=grep)
        with mock.patch.object(opt_verify.subprocess, "run", return_value=fake):
            self.assertEqual(
                opt_verify.gate_only(["madvise-a", "blend", "other", "absent"]),
                ["madvise-a", "other"],
            )


class ProfileHits(unittest.TestCase):
    def test_sums_sites_per_switch(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "profiler.json")
            path.write_text(
                '{"opt_switches": [{"name": "a", "hits": 3, "startup": 9},'
                ' {"name": "a", "hits": 4}, {"name": "b", "hits": 0}]}'
            )
            self.assertEqual(opt_verify.profile_hits(path), {"a": 7, "b": 0})


class Check(unittest.TestCase):
    def fake_run(self, outcome):
        def run(command, names, workdir):
            return outcome(names), "log"

        return run

    def test_pass(self):
        with mock.patch.object(opt_verify, "run", self.fake_run(lambda n: True)):
            self.assertEqual(opt_verify.check(["x"], ["a"], "w")[0], "PASS")

    def test_pre_existing_when_all_off_also_fails(self):
        with mock.patch.object(opt_verify, "run", self.fake_run(lambda n: False)):
            self.assertEqual(opt_verify.check(["x"], ["a"], "w")[0], "PRE-EXISTING")

    def test_bisects_culprit(self):
        names = ["s0", "s1", "s2", "s3"]
        with mock.patch.object(
            opt_verify, "run", self.fake_run(lambda n: "s3" not in n)
        ):
            status, _, culprit, off = opt_verify.check(["x"], names, "w")
        self.assertEqual((status, culprit, off), ("FAIL", ["s3"], True))


class Verdict(unittest.TestCase):
    def test_fail_names_first_step_and_exits_one(self):
        code, line = opt_verify.verdict(["just t (culprit s1), log /l"], [], [])
        self.assertEqual(code, 1)
        self.assertEqual(line, "opt-verify verdict: FAIL, just t (culprit s1), log /l")

    def test_gate_only_needs_measurement_not_pass(self):
        code, line = opt_verify.verdict([], [], ["madvise-a"])
        self.assertEqual(code, 0)
        self.assertIn("NEEDS MEASUREMENT, madvise-a", line)

    def test_pre_existing_warns_with_exit_zero(self):
        code, line = opt_verify.verdict([], ["1 pre-existing"], [])
        self.assertEqual(
            (code, line), (0, "opt-verify verdict: WARN, exit 0; 1 pre-existing")
        )

    def test_clean_run_passes(self):
        self.assertEqual(
            opt_verify.verdict([], [], []), (0, "opt-verify verdict: PASS")
        )


if __name__ == "__main__":
    unittest.main()
