"""cloud-nix-prep: a warm store writes the stamp without fetching; a missing source is fetched."""

import importlib.machinery
import importlib.util
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent


def load():
    loader = importlib.machinery.SourceFileLoader("prep", str(HERE / "cloud-nix-prep"))
    spec = importlib.util.spec_from_loader("prep", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)

    return module


class CloudNixPrep(unittest.TestCase):
    def setUp(self):
        self.prep = load()
        tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, tmp)
        ca = tmp / "ca.crt"
        ca.write_text("x")
        self.prep.CA = ca
        self.prep.STAMP = tmp / "stamp"
        self.prep.NIX_CONF = tmp / "nix.conf"
        self.prep.stamp_key = lambda installable: "key"
        self.prep.github_sources = lambda installable: None
        self.prep.stamp_probe = lambda: "/nix/store/probe"
        self.prep.store_path_for_nar = lambda name, nar: "/nix/store/" + nar
        self.added = []
        self.prep.add_from_git = lambda *args: self.added.append(args)

    def run_main(self, valid):
        with (
            mock.patch.object(self.prep, "store_valid", lambda path: valid),
            mock.patch.object(self.prep.sys, "argv", ["prep"]),
        ):
            self.prep.main()

    def test_valid_store_skips_fetch_and_writes_stamp(self):
        self.run_main(True)

        self.assertEqual(self.added, [])
        self.assertEqual(self.prep.STAMP.read_text(), "key")

    def test_missing_source_is_fetched(self):
        self.run_main(False)

        self.assertTrue(self.added)
        self.assertEqual(self.prep.STAMP.read_text(), "key")

    def test_configure_only_writes_conf_without_the_ca(self):
        self.prep.CA = self.prep.CA.parent / "missing.crt"

        with mock.patch.object(self.prep.sys, "argv", ["prep", "--configure-only"]):
            self.prep.main()

        self.assertIn(self.prep.MARK, self.prep.NIX_CONF.read_text())
        self.assertFalse(self.prep.STAMP.exists())


if __name__ == "__main__":
    unittest.main()
