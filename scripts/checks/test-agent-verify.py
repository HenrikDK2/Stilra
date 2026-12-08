#!/usr/bin/env python3
"""Exercise the acceptance gate in disposable Git repositories; no Stilra builds."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

VERIFY = Path(__file__).with_name("agent-verify.py").resolve()


class GateTests(unittest.TestCase):
    def git(self, root, *argv):
        return subprocess.check_output(
            ["git", "-c", "core.hooksPath=/dev/null", "-C", str(root), *argv],
            stderr=subprocess.STDOUT,
            text=True,
        ).strip()

    def write(self, root, path, body):
        p = root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(body, encoding="utf-8")

    def commit(self, root, message):
        self.git(root, "add", "--all")
        self.git(root, "commit", "-qm", message)

        return self.git(root, "rev-parse", "HEAD")

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name).resolve()
        self.src = self.root / "source"
        self.src.mkdir()
        self.git(self.src, "init", "-q")
        self.git(self.src, "config", "user.name", "Gate fixture")
        self.git(self.src, "config", "user.email", "fixture@example.invalid")
        self.write(self.src, "product.txt", "wrong\n")
        self.write(self.src, "harness.py", 'print("gate OK")\n')
        self.write(self.src, "README.md", "original\n")
        self.base = self.commit(self.src, "base")
        self.write(
            self.src,
            "tests/regression.py",
            """from pathlib import Path
if Path('product.txt').read_text().strip() != 'correct':
    print('ASSERT: value incorrect')
    raise SystemExit(1)
print('regression passed')
""",
        )
        self.red_sha = self.commit(self.src, "test first")
        self.write(self.src, "product.txt", "correct\n")
        self.candidate = self.commit(self.src, "fix")
        self.red, self.green = self.root / "red", self.root / "green"

        for path, revision in ((self.red, self.red_sha), (self.green, self.candidate)):
            self.git(self.root, "clone", "-q", str(self.src), str(path))
            self.git(path, "config", "user.name", "Gate fixture")
            self.git(path, "config", "user.email", "fixture@example.invalid")
            self.git(path, "checkout", "-q", "--detach", revision)

        self.policy_file, self.review_file = self.root / "policy.json", self.root / "review.json"
        self.output = self.root / "evidence"
        self.policy = {
            "version": 1,
            "task": "fixture",
            "kind": "behavior",
            "base": self.base,
            "goal": "fix value",
            "implementer": "worker-1",
            "owned": ["product.txt", "tests/"],
            "contracts": ["fixture.value"],
            "acceptance": ["correct value"],
            "plan": ["test", "fix"],
            "reuse": "existing product value",
            "open_risks": [],
            "risk_evidence": [],
            "freeze": ["tests/", "harness.py"],
            "regression": {
                "test_paths": ["tests/regression.py"],
                "argv": [sys.executable, "-B", "tests/regression.py"],
                "red_exit": 1,
                "assertion": "ASSERT: value incorrect",
                "timeout_s": 10,
            },
            "gates": [
                {"name": "lint", "argv": [sys.executable, "-B", "harness.py"], "timeout_s": 10}
            ],
        }
        self.review = {
            "task": "fixture",
            "revision": self.candidate,
            "session": "fresh-audit-1",
            "result": "pass",
            "acceptance": ["correct value"],
            "findings": [],
            "evidence": ["review-diff"],
        }

    def save(self):
        self.policy_file.write_text(json.dumps(self.policy), encoding="utf-8")
        self.review["policy_sha256"] = hashlib.sha256(self.policy_file.read_bytes()).hexdigest()
        self.review_file.write_text(json.dumps(self.review), encoding="utf-8")

    def invoke(self, *args):
        return subprocess.run(
            [sys.executable, str(VERIFY), *map(str, args)], capture_output=True, text=True
        )

    def verify(self, *, save=True, red=True, candidate=None, output=None):
        if save:
            self.save()

        args = [
            "verify",
            self.policy_file,
            "--review",
            self.review_file,
            "--green",
            self.green,
            "--candidate",
            candidate or self.candidate,
            "--output",
            output or self.output,
        ]

        if red:
            args += ["--red", self.red, "--red-sha", self.red_sha]

        return self.invoke(*args)

    def rejected(self, result, detail):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(detail, result.stderr)

    def advance(self, path, body):
        self.write(self.green, path, body)
        self.candidate = self.commit(self.green, "changed candidate")
        self.review["revision"] = self.candidate

    def test_valid_plan_red_green_review_and_log_hashes(self):
        self.save()
        self.assertEqual(self.invoke("plan", self.policy_file).returncode, 0)
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads((self.output / "result.json").read_text())
        self.assertEqual(report["result"], "pass")
        self.assertEqual(report["candidate"], self.candidate)
        self.assertEqual([x["exit"] for x in report["gates"]], [1, 0, 0])

        for row in report["gates"]:
            self.assertTrue(row["passed"])
            self.assertEqual(
                row["log_sha256"],
                hashlib.sha256((self.output / row["log"]).read_bytes()).hexdigest(),
            )

        before = (self.output / "result.json").read_bytes()
        self.rejected(self.verify(), "File exists")
        self.assertEqual(before, (self.output / "result.json").read_bytes())

    def test_open_risk_and_missing_red_not_approved(self):
        self.policy["open_risks"] = ["unresolved"]
        self.save()
        self.rejected(self.invoke("plan", self.policy_file), "open risks")
        self.policy["open_risks"] = []
        self.rejected(self.verify(red=False), "red checkout")

    def test_same_reviewer_stale_revision_and_unresolved_review(self):
        self.review["session"] = "worker-1"
        self.rejected(self.verify(), "independent reviewer")
        self.review["session"] = "fresh-audit-1"
        self.review["revision"] = self.red_sha
        self.rejected(self.verify(), "task/revision")
        self.review["revision"] = self.candidate
        self.review["findings"] = ["missing test"]
        self.rejected(self.verify(), "unresolved findings")

    def test_stale_review_policy(self):
        self.save()
        self.policy["goal"] = "changed after review"
        self.policy_file.write_text(json.dumps(self.policy), encoding="utf-8")
        self.rejected(self.verify(save=False), "not pinned")

    def test_missing_review_acceptance(self):
        self.review["acceptance"] = []
        self.rejected(self.verify(), "coverage/evidence")

    def test_dirty_and_wrong_candidate(self):
        self.rejected(self.verify(candidate=self.red_sha), "revision mismatch")
        self.write(self.green, "product.txt", "uncommitted\n")
        self.rejected(self.verify(), "not clean")

    def test_test_tampering_rejected_even_when_test_would_pass(self):
        self.advance("tests/regression.py", 'print("always pass")\n')
        self.rejected(self.verify(), "tests/harness changed")

    def test_harness_changes_rejected(self):
        self.policy["owned"].append("harness.py")
        self.advance("harness.py", 'print("always pass")\n')
        self.rejected(self.verify(), "tests/harness changed")

    def test_scope_and_red_checkpoint(self):
        self.policy["regression"]["test_paths"] = ["tests/other.py"]
        self.rejected(self.verify(), "unapproved non-test paths")
        self.policy["regression"]["test_paths"] = ["tests/regression.py"]
        self.advance("README.md", "out of scope\n")
        self.rejected(self.verify(), "out-of-scope")

    def test_wrong_failure_is_not_regression_evidence(self):
        self.policy["regression"]["assertion"] = "unrelated setup error"
        self.rejected(self.verify(), "approved assertion")
        report = json.loads((self.output / "result.json").read_text())
        self.assertEqual(report["result"], "fail")
        self.assertEqual(len(report["gates"]), 1)

    def test_green_failure_and_gate_failure(self):
        self.advance("product.txt", "still wrong\n")
        self.rejected(self.verify(), "green: unexpected exit")
        self.advance("product.txt", "correct\n")
        self.policy["gates"][0]["argv"] = [sys.executable, "-c", "raise SystemExit(4)"]
        other = self.root / "other-evidence"
        self.rejected(self.verify(output=other), "lint: unexpected exit")
        self.assertEqual(json.loads((other / "result.json").read_text())["result"], "fail")

    def test_docs_only_uses_non_regression_reason_and_protects_tests(self):
        self.git(self.green, "checkout", "-q", "--detach", self.base)
        self.advance("README.md", "changed docs\n")
        self.policy.update(
            kind="docs", owned=["README.md"], no_regression_reason="no product behavior changed"
        )
        self.policy.pop("regression")
        result = self.verify(red=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(json.loads((self.output / "result.json").read_text())["gates"]), 1)
        self.policy["owned"].append("harness.py")
        self.advance("harness.py", 'print("always pass")\n')
        self.rejected(self.verify(red=False), "protected tests/harness changed")

    def test_evidence_inside_candidate_rejected(self):
        self.rejected(self.verify(output=self.green / "evidence"), "outside checkouts")

    def test_invalid_path_duplicate_json_and_missing_reason(self):
        self.policy["owned"] = ["../escape"]
        self.save()
        self.rejected(self.invoke("plan", self.policy_file), "unsafe path")
        self.policy_file.write_text('{"version":1,"version":1}')
        self.rejected(self.invoke("plan", self.policy_file), "duplicate key")
        self.policy["owned"] = ["product.txt"]
        self.policy["kind"] = "maintenance"
        self.policy.pop("regression")
        self.save()
        self.rejected(self.invoke("plan", self.policy_file), "justification")


if __name__ == "__main__":
    unittest.main(verbosity=2)
