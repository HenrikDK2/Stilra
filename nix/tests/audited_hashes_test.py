#!/usr/bin/env python3
"""A stale audited hash must fail loudly, in the fast check and in Nix evaluation."""

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from audited_hashes import TABLE, problems

ROOT = Path(__file__).resolve().parents[2]
SOURCES = [
    TABLE,
    "Cargo.lock",
    "libs/support/log/build.rs",
    "libs/platform/sys-vulkan/shaders/mod.rs",
]


class AuditedHashes(unittest.TestCase):
    def copy(self, temporary):
        for relative in SOURCES:
            target = Path(temporary) / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / relative, target)
        return Path(temporary)

    def test_current_hashes_match(self):
        self.assertEqual(problems(ROOT), [])

    def test_stale_hash_fails_with_actionable_message(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = self.copy(temporary)
            with (root / "Cargo.lock").open("a") as lock:
                lock.write("# stale\n")
            [message] = problems(root)
        self.assertRegex(
            message,
            r"^Cargo\.lock audited-hash: sha256 is [0-9a-f]{64}, "
            r"expected [0-9a-f]{64}\. Fix: review",
        )
        self.assertIn(f"re-pin its hash in {TABLE}", message)

    @unittest.skipUnless(shutil.which("nix"), "nix is not installed")
    def test_nix_evaluation_throws_on_stale_hash(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = self.copy(temporary)
            (root / "libs/platform/sys-vulkan/shaders/mod.rs").write_text("// stale\n")
            expression = f'(import {ROOT}/nix/lib/audited.nix {{ root = /. + "{root}"; }}).checked'
            result = subprocess.run(
                ["nix", "eval", "--impure", "--expr", expression],
                text=True,
                capture_output=True,
                check=False,
            )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("shaders/mod.rs audited-hash: sha256 is", result.stderr)
        self.assertIn("Fix: review the change", result.stderr)


if __name__ == "__main__":
    unittest.main()
