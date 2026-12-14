"""Disposable repositories with real Cargo and fixed stand-ins for other setup phases."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
FIRST_DATE = 946684800


class SetupCase(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="stilra-cloud-setup-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.env = os.environ.copy()
        for name in (
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_TARGET_DIR",
            "CARGO_BUILD_BUILD_DIR",
            "WM_COLD_TARGET",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "GIT_AUTHOR_DATE",
            "GIT_COMMITTER_DATE",
        ):
            self.env.pop(name, None)
        self.env.update(
            {
                "GIT_AUTHOR_NAME": "Stilra setup fixture",
                "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
                "GIT_COMMITTER_NAME": "Stilra setup fixture",
                "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
                "CLOUD_SETUP_TEST_LOG": str(self.root / ".target/fixture-phases.log"),
                "PATH": str(self.root / "bin") + os.pathsep + self.env["PATH"],
            }
        )
        self.write(
            "Cargo.toml",
            """[package]
name = "mtime-probe"
version = "0.1.0"
edition = "2024"

[profile.dev]
debug = "line-tables-only"
codegen-units = 32

[profile.flow]
inherits = "dev"
opt-level = 1
debug = 0
""",
        )
        self.write(
            ".cargo/config.toml",
            '[build]\ntarget-dir = ".target"\nrustflags = ["-C", "force-frame-pointers=yes"]\n',
        )
        self.write(".gitignore", ".target/\n")
        self.main = self.write("src/main.rs", 'fn main() { println!("OLD"); }\n')
        for relative in ("bin/nix", "scripts/dev/dev", "scripts/dev/cloud-nix-prep"):
            target = self.root / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(HERE / "phase.sh", target)
        shutil.copy2(
            REPO / "scripts/dev/cloud-setup", self.root / "scripts/dev/cloud-setup"
        )
        self.git("init", "-q", "--initial-branch=main")
        self.command(["cargo", "generate-lockfile", "--offline"])
        self.first_head = self.commit("initial OLD", FIRST_DATE)
        self.assert_build("OLD", fresh=False)
        self.stamp = self.root / ".target/dev-env/mtimes.stamp"

    def write(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)
        return path

    def command(self, args, env=None):
        result = subprocess.run(
            args,
            check=False,
            cwd=self.root,
            env=env or self.env,
            text=True,
            capture_output=True,
            timeout=30,
        )
        self.assertEqual(
            result.returncode, 0, f"{args}\n{result.stdout}\n{result.stderr}"
        )
        return result

    def git(self, *args, env=None):
        return self.command(
            ["git", "-c", "core.hooksPath=/dev/null", *args], env
        ).stdout.strip()

    def commit(self, message, date):
        env = self.env | {
            "GIT_AUTHOR_DATE": f"@{date} +0000",
            "GIT_COMMITTER_DATE": f"@{date} +0000",
        }
        self.git("add", ".")
        self.git("commit", "-qm", message, env=env)
        return self.git("rev-parse", "HEAD")

    def change_source(self, date):
        self.main.write_text('fn main() { println!("NEW"); }\n')
        second = self.commit("changed NEW", date)
        self.assertNotEqual(second, self.first_head)
        self.assertEqual(self.git("status", "--porcelain"), "")
        references = list(self.root.glob(".target/**/invoked.timestamp"))
        self.assertTrue(references)
        reference = max(path.stat().st_mtime_ns for path in references)
        self.assertGreater(self.main.stat().st_mtime_ns, reference)
        self.assertLess(date * 1_000_000_000, reference)

    def run_setup(self):
        self.command(["bash", str(self.root / "scripts/dev/cloud-setup")])
        calls = (self.root / ".target/fixture-phases.log").read_text().splitlines()
        self.assertEqual(sum(call.startswith("dev ") for call in calls), 7)
        self.assertEqual(sum(call.startswith("cloud-nix-prep") for call in calls), 2)

    def assert_build(self, expected, *, fresh):
        result = self.command(
            [
                "cargo",
                "build",
                "--offline",
                "--locked",
                "--profile",
                "flow",
                "--message-format=json",
            ]
        )
        artifacts = [
            record
            for line in result.stdout.splitlines()
            if (record := json.loads(line)).get("reason") == "compiler-artifact"
        ]
        self.assertEqual(len(artifacts), 1)
        output = self.command(
            [str(self.root / ".target/flow/mtime-probe")]
        ).stdout.strip()
        self.assertEqual(
            output, expected, f"Cargo fresh={artifacts[0]['fresh']}; {result.stderr}"
        )
        self.assertEqual(artifacts[0]["fresh"], fresh)
