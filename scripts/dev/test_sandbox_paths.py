"""sandbox: a registry mounted under the home directory must not hide other home entries."""

import importlib.machinery
import importlib.util
from pathlib import Path
import tempfile
import unittest

HERE = Path(__file__).resolve().parent


def load():
    loader = importlib.machinery.SourceFileLoader("sandbox", str(HERE / "sandbox"))
    spec = importlib.util.spec_from_loader("sandbox", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)

    return module


class Unmounted(unittest.TestCase):
    def setUp(self):
        self.sandbox = load()
        self.tmp = tempfile.TemporaryDirectory()
        self.home = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_mount_outside_home_checks_home(self):
        mounts = [Path("/tmp/cargo/registry/src")]

        self.assertEqual(self.sandbox.unmounted(self.home, mounts), [self.home])

    def test_only_mount_ancestors_are_allowed(self):
        for name in (".cargo/registry/src", ".cargo/registry/cache", ".cargo/bin", ".ssh"):
            (self.home / name).mkdir(parents=True)

        mounts = [self.home / ".cargo/registry/src", self.home / ".cargo/registry/cache"]
        found = self.sandbox.unmounted(self.home, mounts)

        self.assertEqual(sorted(found), sorted([self.home / ".cargo/bin", self.home / ".ssh"]))

    def test_nothing_else_still_returns_a_checkable_path(self):
        (self.home / ".cargo/registry/src").mkdir(parents=True)
        found = self.sandbox.unmounted(self.home, [self.home / ".cargo/registry/src"])

        self.assertEqual(len(found), 1)
        self.assertFalse(found[0].exists())


if __name__ == "__main__":
    unittest.main()
