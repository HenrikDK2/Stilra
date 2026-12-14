#!/usr/bin/env python3
"""Real Cargo regression cases for setup timestamp preservation; no Nix or network."""

import unittest

from support import FIRST_DATE, SetupCase


class Freshness(SetupCase):
    def check_clean_commit(self, date):
        self.change_source(date)
        before = self.main.stat().st_mtime_ns
        self.run_setup()
        self.assert_build("NEW", fresh=False)
        self.assertEqual(self.main.stat().st_mtime_ns, before)
        self.assertFalse(self.stamp.exists())

    def test_same_second_commit_dates_cannot_hide_new_source(self):
        self.check_clean_commit(FIRST_DATE)

    def test_later_commit_older_than_cached_build_cannot_hide_new_source(self):
        self.check_clean_commit(FIRST_DATE + 86400)

    def test_existing_marker_is_left_unchanged(self):
        self.write(".target/dev-env/mtimes.stamp", self.first_head + "\n")
        marker = self.stamp.read_bytes(), self.stamp.stat().st_mtime_ns
        self.change_source(FIRST_DATE + 86400)
        before = self.main.stat().st_mtime_ns
        self.run_setup()
        self.assert_build("NEW", fresh=False)
        self.assertEqual(self.main.stat().st_mtime_ns, before)
        self.assertEqual(
            (self.stamp.read_bytes(), self.stamp.stat().st_mtime_ns), marker
        )

    def test_dirty_source_keeps_its_timestamp_and_rebuilds(self):
        self.main.write_text('fn main() { println!("NEW"); }\n')
        before = self.main.stat().st_mtime_ns
        self.assertNotEqual(self.git("status", "--porcelain"), "")
        self.run_setup()
        self.assert_build("NEW", fresh=False)
        self.assertEqual(self.main.stat().st_mtime_ns, before)
        self.assertFalse(self.stamp.exists())

    def test_unchanged_warm_artifact_stays_fresh(self):
        self.run_setup()
        self.assert_build("OLD", fresh=True)


if __name__ == "__main__":
    unittest.main(verbosity=2)
