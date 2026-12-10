"""Journey selection: crate graph, name reach and the path map, against the real repository.

python3 scripts/dev/test_journey_select.py   (also run by test-lead-tools.py)
"""

import json
import shutil
import subprocess
import sys
import time
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "scripts/journey"))

import changed_cases  # noqa: E402
import crate_graph  # noqa: E402
import crate_symbols  # noqa: E402
import journey_paths  # noqa: E402

CASES = changed_cases.case_names()
GRAPH = crate_graph.load()


def select(*paths):
    return journey_paths.select(paths, CASES, graph=GRAPH)


class CrateGraphTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which("cargo"), "cargo not on PATH")
    def test_matches_cargo_metadata(self):
        out = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--offline", "--no-deps"],
            cwd=REPO,
            text=True,
        )
        packages = {p["name"]: p for p in json.loads(out)["packages"]}

        self.assertEqual(set(packages), set(GRAPH))

        for name, package in packages.items():
            deps = {d["name"] for d in package["dependencies"] if d["kind"] != "dev"}

            self.assertEqual(deps & set(packages), GRAPH[name].deps, name)

    def test_reverse_closure_includes_dependents(self):
        reached = crate_graph.reverse(GRAPH, {"stilra-color"})

        self.assertIn("wm", reached)
        self.assertIn("panel", reached)
        self.assertNotIn("stilra-sys", reached)


class ReachTest(unittest.TestCase):
    def test_declared_names_and_mentions(self):
        scanned = {
            "a.rs": crate_symbols.scan_file(
                "pub struct Eetf;\nimpl Eetf {\n    pub fn curve_value(&self) {}\n}\n"
            ),
            "b.rs": crate_symbols.scan_file("pub fn wrap_curve(e: Eetf) {}\n"),
            "c.rs": crate_symbols.scan_file("pub fn unrelated_helper() {}\n"),
        }
        names = crate_symbols.reach(scanned, ["a.rs"])

        self.assertIn("Eetf", names)
        self.assertIn("wrap_curve", names)
        self.assertNotIn("unrelated_helper", names)
        self.assertEqual(crate_symbols.mentions({"x.rs": scanned["b.rs"]}, {"Eetf"}), {"x.rs"})

    def test_plain_lowercase_word_is_not_a_mention(self):
        found = crate_symbols.scan_file("fn f() { let decode = 1; decode + 1; }\n")

        self.assertNotIn("decode", found[1])


class SelectionTest(unittest.TestCase):
    def test_leaf_package_selects_its_cases(self):
        chosen, _ = select("packages/on-screen-display/osd/src/main.rs")

        self.assertEqual(chosen, ["osd-power"])

    def test_crate_tests_select_nothing(self):
        chosen, _ = select("libs/toolkit/color/tests/anything.rs")

        self.assertEqual(chosen, [])

    def test_compositor_subtree_tags(self):
        chosen, _ = select("packages/wm/wm/src/xwayland/keys.rs")

        self.assertIn("xwayland-buttons", chosen)
        self.assertLess(len(chosen), len(CASES) // 2)

    def test_drm_backend_is_not_journey_covered(self):
        chosen, _ = select("packages/wm/wm/src/backend/kms/plan.rs")

        self.assertEqual(chosen, [])

    def test_render_core_runs_all(self):
        chosen, reason = select("packages/wm/wm/src/render/paint.rs")

        self.assertIsNone(chosen, reason)

    def test_dependency_selects_by_mention(self):
        chosen, reason = select("libs/toolkit/color/src/temperature.rs")

        self.assertIsNotNone(chosen, reason)
        self.assertLess(len(chosen), len(CASES) * 0.4)

    def test_foundation_crate_runs_all(self):
        chosen, _ = select("libs/platform/sys/src/lib.rs")

        self.assertIsNone(chosen)

    def test_unknown_path_runs_all(self):
        chosen, reason = select("brand-new-top-level.txt")

        self.assertIsNone(chosen)
        self.assertIn("no entry", reason)

    def test_unmapped_compositor_file_runs_all(self):
        chosen, reason = select("packages/wm/wm/src/zzz_new_module.rs")

        self.assertIsNone(chosen)
        self.assertIn("no entry", reason)

    def test_union_over_paths(self):
        one, _ = select("packages/on-screen-display/osd/src/main.rs")
        both, _ = select(
            "packages/on-screen-display/osd/src/main.rs",
            "packages/greeter/stilra-greeter/src/main.rs",
        )

        self.assertGreater(len(both), len(one))

    def test_selection_is_fast_when_warm(self):
        select("libs/toolkit/color/src/temperature.rs")
        started = time.monotonic()
        select("libs/toolkit/color/src/temperature.rs")

        self.assertLess(time.monotonic() - started, 1.0)


if __name__ == "__main__":
    unittest.main()
