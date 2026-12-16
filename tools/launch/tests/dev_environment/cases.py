#!/usr/bin/env python3
"""Command-count and state tests, not measurements of real Nix startup latency."""

import json
import os
import shutil
import sys
import unittest
from pathlib import Path

from concurrency import Concurrency
from inputs import Inputs
from support import CWD_COMMAND, EnvironmentCase

__all__ = ["Cache", "Concurrency", "Failure", "Inputs"]


class Cache(EnvironmentCase):
    def test_sourced_path_preserves_unlock_cwd_arguments_and_status(self):
        host_bin = self.origin / "host bin"
        host_bin.mkdir()
        (host_bin / "flock").symlink_to(shutil.which("flock"))
        code = (
            "import json,os,sys; print(json.dumps([os.getcwd(),sys.argv[1:]])); "
            "sys.exit(23)"
        )
        arguments = ["two words", "", "*"]
        result = self.invoke(
            [sys.executable, "-c", code, *arguments],
            DEV_TEST_SHELL_PATH="/no-host-flock",
            PATH="./host bin" + os.pathsep + self.environment()["PATH"],
        )
        self.assertEqual(result.returncode, 23, result.stderr)
        self.assertEqual(json.loads(result.stdout), [str(self.origin), arguments])
        self.success()
        self.assertEqual(self.count("print-dev-env"), 1)

    def test_file_boundaries_are_part_of_the_key(self):
        first = self.success()
        self.write("nix/a.nix", "12")
        self.write("nix/b.nix", "3")
        self.assertNotEqual(self.success(), first)
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_renamed_inputs_change_the_key(self):
        first = self.success()
        (self.root / "nix/b.nix").rename(self.root / "nix/renamed.nix")
        self.assertNotEqual(self.success(), first)
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_input_names_can_contain_spaces(self):
        self.write("nix/name with spaces.nix", "1")
        self.success()
        self.assertEqual(self.count("print-dev-env"), 1)

    def test_missing_required_input_stops_preparation(self):
        (self.root / "tools/scripts/dev/mold-linker").unlink()
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.count("print-dev-env"), 0)
        self.assertEqual(list(self.directory.glob("*.sh")), [])

    def test_distinct_worktrees_do_not_reuse_a_shared_cache(self):
        other = self.root / "other-checkout"
        other.mkdir()
        for directory in ("tools", "nix"):
            shutil.copytree(self.root / directory, other / directory)
        for name in ("flake.nix", "flake.lock"):
            shutil.copy2(self.root / name, other / name)
        (self.root / ".target").mkdir()
        (other / ".target").symlink_to(self.root / ".target", target_is_directory=True)
        first = self.success()
        second = self.success(script=other / "tools/scripts/dev/dev")
        self.assertNotEqual(Path(first).name, Path(second).name)
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_symlink_alias_reuses_the_canonical_worktree_cache(self):
        alias = self.root / "alias"
        alias.symlink_to(self.root, target_is_directory=True)
        first = self.success()
        self.assertEqual(self.success(script=alias / "tools/scripts/dev/dev"), first)
        self.assertEqual(self.count("print-dev-env"), 1)
        self.assertEqual(
            self.success(CWD_COMMAND, script=alias / "tools/scripts/dev/dev"),
            str(self.origin),
        )

    def test_warm_reuse_requires_the_profile(self):
        first = self.success()
        self.assertEqual(self.success(), first)
        self.assertEqual(self.count("print-dev-env"), 1)
        for profile in self.directory.glob("profile-*"):
            profile.unlink()
        self.success()
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_cleanup_only_removes_owned_cache_names(self):
        unrelated = self.write(".target/dev-env/unrelated.sh", "keep\n")
        manual = self.write(".target/dev-env/profile-manual", "keep\n")
        old = Path(self.success())
        self.write("nix/a.nix", "42")
        self.success()
        self.assertFalse(old.exists())
        self.assertTrue(unrelated.is_file())
        self.assertTrue(manual.is_file())

    def test_cleanup_recognizes_only_nix_shell_directories(self):
        unrelated = self.root / "unrelated-empty-directory"
        unrelated.mkdir()
        self.success(CWD_COMMAND, DEV_TEST_BUILD_TOP=str(unrelated))
        self.assertTrue(unrelated.is_dir())
        generated = self.root / "nix-shell.fixture"
        generated.mkdir()
        self.success(
            CWD_COMMAND, DEV_TEST_BUILD_TOP=str(generated), STILRA_DEV_REFRESH="1"
        )
        self.assertFalse(generated.exists())
        nested = self.root / "nix-shell.parent/unrelated-child"
        nested.mkdir(parents=True)
        self.success(
            CWD_COMMAND, DEV_TEST_BUILD_TOP=str(nested), STILRA_DEV_REFRESH="1"
        )
        self.assertTrue(nested.is_dir())


class Failure(EnvironmentCase):
    def test_download_failure_gets_one_preparation_and_retry(self):
        self.assertEqual(self.success(CWD_COMMAND, "network-once"), str(self.origin))
        self.assertEqual(self.count("print-dev-env"), 2)
        self.assertEqual(self.count("prep"), 1)
        self.assert_no_attempt_files()

    def test_repeated_download_failure_does_not_publish(self):
        result = self.invoke(CWD_COMMAND, "network-always")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.count("print-dev-env"), 2)
        self.assertEqual(self.count("prep"), 1)
        self.assertEqual(list(self.directory.glob("*.sh")), [])
        self.assert_no_attempt_files()

    def test_failed_preparation_does_not_retry_or_publish(self):
        result = self.invoke(CWD_COMMAND, "prep-fails")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.count("print-dev-env"), 1)
        self.assertEqual(self.count("prep"), 1)
        self.assertEqual(list(self.directory.glob("*.sh")), [])

    def test_fallback_preserves_the_original_directory(self):
        self.assertEqual(self.success(CWD_COMMAND, "other-failure"), str(self.origin))
        self.assertEqual(self.count("develop"), 1)
        develop = next(event for event in self.events() if event["action"] == "develop")
        self.assertEqual(
            develop["args"], ["develop", str(self.root), "-c", *CWD_COMMAND]
        )

    def test_success_without_an_environment_is_not_published(self):
        result = self.invoke(mode="empty-success")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(list(self.directory.glob("*.sh")), [])

    def test_success_without_a_profile_is_not_published(self):
        result = self.invoke(mode="missing-profile")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(list(self.directory.glob("*.sh")), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
