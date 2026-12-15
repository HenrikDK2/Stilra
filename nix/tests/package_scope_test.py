"""Independent Cargo closure controls for the fast component check."""

from contextlib import redirect_stdout
from io import StringIO
import unittest

from package_scope import PACKAGES, check


class ScopeTests(unittest.TestCase):
    def setUp(self):
        def member(name, *deps):
            return {
                "name": name,
                "manifest_path": f"/repo/{name}/Cargo.toml",
                "dependencies": [{"path": f"/repo/{path}", "kind": kind} for path, kind in deps],
            }

        self.metadata = {
            "workspace_root": "/repo",
            "packages": [
                member("app", ("service", None), ("test", "dev")),
                member("service", ("builder", "build")),
                member("builder"),
                member("test"),
            ],
        }
        self.scopes = {
            name: {
                "crates": ["app"],
                "filtered": True,
                "selected": ["app", "service", "builder", "resource-owner"],
            }
            for name in PACKAGES
        }

    def run_check(self):
        with redirect_stdout(StringIO()):
            check(self.scopes, self.metadata)

    def test_build_dependency_is_required_even_when_tree_targets_match(self):
        self.run_check()
        self.scopes["files"]["selected"].remove("builder")
        with self.assertRaisesRegex(ValueError, "files: missing Cargo members.*builder"):
            self.run_check()

    def test_full_source_requires_an_explanation(self):
        self.scopes["files"] = {"filtered": False, "fallback": ["unknown include"]}
        self.run_check()
        self.scopes["files"]["fallback"] = []
        with self.assertRaisesRegex(ValueError, "unexplained"):
            self.run_check()

    def test_missing_component(self):
        del self.scopes["panel"]
        with self.assertRaisesRegex(ValueError, "panel"):
            self.run_check()


if __name__ == "__main__":
    unittest.main()
