#!/usr/bin/env python3
"""Preparation state and Nix command counts; real Nix is not required or timed."""

import json
import os
import unittest

from fake_nix import PATH_A, PATH_B, PATH_SOURCE
from support import PreparationCase


class Completion(PreparationCase):
    def test_manifest_tracks_every_locked_and_prepared_path(self):
        self.success()
        record = self.manifest()
        self.assertEqual(record["version"], 2)
        self.assertEqual(record["key"], self.success(action="key"))
        self.assertEqual(record["paths"], sorted([PATH_A, PATH_B, PATH_SOURCE]))

    def test_warm_reuse_is_one_batched_validity_command(self):
        self.success()
        before = len(self.events())
        self.success()
        self.assertEqual(
            self.events()[before:],
            [["nix-store", "--check-validity", *sorted([PATH_A, PATH_B, PATH_SOURCE])]],
        )

    def test_missing_second_locked_input_is_repaired(self):
        self.success()
        self.remove_store_path(PATH_B)
        self.success()
        self.assert_store_path(PATH_B)
        self.assertIn(PATH_SOURCE, self.manifest()["paths"])

    def test_missing_prepared_source_is_repaired(self):
        self.success()
        self.remove_store_path(PATH_SOURCE)
        self.success()
        self.assert_store_path(PATH_SOURCE)

    def test_initially_realized_source_is_recorded_and_repaired_after_removal(self):
        self.add_store_path(PATH_SOURCE)
        self.success()
        recorded = PATH_SOURCE in self.manifest()["paths"]
        self.remove_store_path(PATH_SOURCE)
        self.success()
        self.assert_store_path(PATH_SOURCE)
        self.assertTrue(recorded)
        queries = [
            event
            for event in self.events()
            if event[:3] == ["nix", "derivation", "show"]
        ]
        expected = [
            "nix",
            "derivation",
            "show",
            "--recursive",
            f"{self.root}#devShells.x86_64-linux.default",
        ]
        self.assertEqual(queries, [expected, expected])

    def test_legacy_stamp_is_upgraded_by_preparation(self):
        key = self.success(action="key")
        self.write(".target/dev-env/cloud-nix-prep.stamp", key)
        self.success()
        self.assert_store_path(PATH_SOURCE)
        self.assertEqual(self.manifest()["version"], 2)
        self.assertEqual(self.count("nix", "build"), 1)

    def test_partial_version_one_manifest_requires_full_discovery(self):
        self.add_store_path(PATH_SOURCE)
        key = self.success(action="key")
        self.write(
            ".target/dev-env/cloud-nix-prep.stamp",
            json.dumps(
                {
                    "version": 1,
                    "key": key,
                    "paths": sorted([PATH_A, PATH_B]),
                }
            ),
        )
        self.success()
        self.assertEqual(self.manifest()["version"], 2)
        self.assertIn(PATH_SOURCE, self.manifest()["paths"])
        self.assertEqual(self.count("nix", "derivation", "show"), 1)

    def test_configure_only_does_not_require_a_ca_or_call_nix(self):
        (self.root / "proxy-ca").unlink()
        self.success(action="configure")
        self.assertTrue((self.root / ".config/nix/nix.conf").is_file())
        self.assertFalse(self.stamp.exists())
        self.assertEqual(self.events(), [])

    def test_without_a_ca_preparation_remains_a_no_op(self):
        (self.root / "proxy-ca").unlink()
        self.success()
        self.assertFalse(self.stamp.exists())
        self.assertFalse((self.root / ".config/nix/nix.conf").exists())
        self.assertEqual(self.events(), [])


class Failure(PreparationCase):
    def assert_failure_without_completion(self, mode):
        result = self.invoke(mode)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.stamp.exists())

    def test_failed_dry_run_does_not_publish_success(self):
        self.assert_failure_without_completion("dry-run-fails")

    def test_failed_path_evaluation_does_not_publish_success(self):
        self.assert_failure_without_completion("eval-fails")

    def test_empty_expected_path_does_not_publish_success(self):
        self.assert_failure_without_completion("eval-empty")

    def test_fixed_output_mismatch_does_not_publish_success(self):
        self.assert_failure_without_completion("mismatch")

    def test_missing_derivation_output_path_does_not_publish_success(self):
        self.assert_failure_without_completion("missing-output")

    def test_failed_derivation_query_does_not_publish_success(self):
        self.assert_failure_without_completion("query-fails")

    def test_invalid_derivation_query_does_not_publish_success(self):
        self.assert_failure_without_completion("query-invalid")

    def test_empty_derivation_query_does_not_publish_success(self):
        self.assert_failure_without_completion("query-empty")

    def assert_previous_completion_is_preserved(self, mode):
        self.success()
        previous = self.stamp.read_bytes(), self.stamp.stat().st_mtime_ns
        self.write("nix/a.nix", "42")
        self.assertNotEqual(self.invoke(mode).returncode, 0)
        self.assertEqual(
            (self.stamp.read_bytes(), self.stamp.stat().st_mtime_ns), previous
        )
        self.assertEqual(list(self.stamp.parent.glob(".cloud-nix-prep.*.new")), [])

    def test_failed_refresh_preserves_previous_completion(self):
        self.assert_previous_completion_is_preserved("dry-run-fails")

    def test_failed_atomic_publication_preserves_previous_completion(self):
        self.assert_previous_completion_is_preserved("replace-fails")


class Inputs(PreparationCase):
    def test_linked_file_contents_change_the_key(self):
        target = self.write("external/input.nix", "1")
        (self.root / "nix/linked.nix").symlink_to("../external/input.nix")
        before = self.success(action="key")
        target.write_text("2")
        self.assertNotEqual(self.success(action="key"), before)

    def test_linked_directory_contents_change_the_key(self):
        target = self.write("external/module/input.nix", "1")
        (self.root / "nix/linked").symlink_to("../external/module")
        before = self.success(action="key")
        target.write_text("2")
        self.assertNotEqual(self.success(action="key"), before)

    def test_retargeting_identical_contents_changes_the_key(self):
        self.write("nix/a.nix", "same")
        self.write("nix/b.nix", "same")
        link = self.root / "nix/linked.nix"
        link.symlink_to("a.nix")
        before = self.success(action="key")
        link.unlink()
        link.symlink_to("b.nix")
        self.assertNotEqual(self.success(action="key"), before)

    def test_intermediate_link_spelling_changes_the_key(self):
        self.write("external/input.nix", "same")
        intermediate = self.root / "external/alias.nix"
        intermediate.symlink_to("input.nix")
        (self.root / "nix/linked.nix").symlink_to("../external/alias.nix")
        before = self.success(action="key")
        intermediate.unlink()
        intermediate.symlink_to("./input.nix")
        self.assertNotEqual(self.success(action="key"), before)

    def assert_invalid_input(self, mode="normal"):
        result = self.invoke(mode, action="key")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")
        self.assertFalse(self.stamp.exists())
        self.assertEqual(self.events(), [])

    def test_dangling_link_stops_preparation(self):
        (self.root / "nix/missing.nix").symlink_to("absent.nix")
        self.assert_invalid_input()

    def test_directory_cycle_stops_preparation(self):
        (self.root / "nix/cycle").symlink_to(".")
        self.assert_invalid_input()

    def test_link_cycle_stops_preparation(self):
        (self.root / "nix/left").symlink_to("right")
        (self.root / "nix/right").symlink_to("left")
        self.assert_invalid_input()

    def test_special_file_stops_preparation(self):
        os.mkfifo(self.root / "nix/unsupported")
        self.assert_invalid_input()

    def test_read_failure_does_not_return_a_key(self):
        self.assert_invalid_input("key-read-fails")

    def test_traversal_failure_does_not_return_a_key(self):
        self.assert_invalid_input("key-walk-fails")

    def test_bad_link_preserves_previous_completion(self):
        self.success()
        before = self.stamp.read_bytes()
        (self.root / "nix/missing.nix").symlink_to("absent.nix")
        self.assertNotEqual(self.invoke().returncode, 0)
        self.assertEqual(self.stamp.read_bytes(), before)

    def test_file_boundaries_change_the_key(self):
        before = self.success(action="key")
        self.write("nix/a.nix", "12")
        self.write("nix/b.nix", "3")
        self.assertNotEqual(self.success(action="key"), before)

    def test_input_names_change_the_key(self):
        before = self.success(action="key")
        (self.root / "nix/b.nix").rename(self.root / "nix/name with spaces.nix")
        self.assertNotEqual(self.success(action="key"), before)

    def test_two_callers_share_one_preparation(self):
        first = self.start("delay")
        self.await_build()
        second = self.start()
        for child in (first, second):
            result = self.finish(child)
            self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.count("nix", "build"), 1)

    def test_inputs_changed_during_preparation_are_not_stamped(self):
        child = self.start("delay")
        self.await_build()
        self.write("nix/a.nix", "42")
        result = self.finish(child)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.stamp.exists())
        self.success()
        self.assertEqual(self.count("nix", "build"), 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
