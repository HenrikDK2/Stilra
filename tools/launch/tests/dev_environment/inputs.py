"""Named symlink inputs must either change the key or fail before generation."""

import os
import shlex
import shutil

from support import EnvironmentCase


class Inputs(EnvironmentCase):
    def test_linked_file_contents_change_the_key(self):
        target = self.write("external/input.nix", "1")
        (self.root / "nix/linked.nix").symlink_to("../external/input.nix")
        before = self.success()
        target.write_text("2")
        self.assertNotEqual(self.success(), before)
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_linked_directory_contents_change_the_key(self):
        target = self.write("external/module/input.nix", "1")
        (self.root / "nix/linked").symlink_to("../external/module")
        before = self.success()
        target.write_text("2")
        self.assertNotEqual(self.success(), before)
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_retargeting_identical_contents_changes_the_key(self):
        self.write("nix/a.nix", "same")
        self.write("nix/b.nix", "same")
        link = self.root / "nix/linked.nix"
        link.symlink_to("a.nix")
        before = self.success()
        link.unlink()
        link.symlink_to("b.nix")
        self.assertNotEqual(self.success(), before)

    def test_intermediate_link_spelling_changes_the_key(self):
        self.write("external/input.nix", "same")
        intermediate = self.root / "external/alias.nix"
        intermediate.symlink_to("input.nix")
        (self.root / "nix/linked.nix").symlink_to("../external/alias.nix")
        before = self.success()
        intermediate.unlink()
        intermediate.symlink_to("./input.nix")
        self.assertNotEqual(self.success(), before)

    def assert_invalid_input(self):
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(result.stderr)
        self.assertEqual(self.count("print-dev-env"), 0)
        self.assertEqual(list(self.directory.glob("*.sh")), [])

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

    def test_missing_tree_stops_preparation(self):
        (self.root / "nix").rename(self.root / "removed-nix")
        self.assert_invalid_input()

    def test_hash_read_failure_stops_preparation(self):
        actual = shutil.which("sha256sum")
        self.assertIsNotNone(actual)
        command = self.write(
            "bin/sha256sum",
            "#!/usr/bin/env bash\n"
            "for argument do if [[ $argument = nix/a.nix ]]; then\n"
            "echo 'fixture input read failed' >&2; exit 7; fi; done\n"
            f'exec {shlex.quote(actual)} "$@"\n',
        )
        command.chmod(0o755)
        self.assert_invalid_input()
