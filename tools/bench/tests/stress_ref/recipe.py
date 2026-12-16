"""Run the actual Just recipe with command fixtures to verify phase boundaries and flags."""

import ast
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import textwrap
from pathlib import Path

REPOSITORY = Path(sys.argv[1]).resolve()
COMMAND = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
with Path('calls.jsonl').open('a') as output:
    output.write(json.dumps([Path(sys.argv[0]).name, *sys.argv[1:]]) + '\\n')
phase = 'release' if '--profile' in sys.argv else 'tool'
if Path(sys.argv[0]).name == 'cargo' and os.environ.get('RECIPE_FAIL') == phase:
    sys.exit(23)
"""
PACKAGES = [
    "-p",
    "stilra-wm",
    "-p",
    "wm-bench",
    "-p",
    "stilra-files",
    "-p",
    "stilra-profile",
    "-p",
    "stilra-panel",
]


def executable(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o700)


def check(hidden=False, failure=""):
    with tempfile.TemporaryDirectory() as name:
        root = Path(name)
        executable(root / "bin/cargo", COMMAND)
        executable(root / "tools/scripts/dev/sandbox", COMMAND)
        shutil.copyfile(
            REPOSITORY / "tools/scripts/dev/run", root / "tools/scripts/dev/run"
        )
        (root / "tools/scripts/dev/run").chmod(0o700)
        args = (
            ["--hidden-workspace"]
            if hidden
            else ["--windows", "1", "--files", "0", "--rounds", "0"]
        )
        args += ["--out", ".target/stress/proof"]
        environment = dict(
            os.environ,
            PATH=f"{root / 'bin'}:{os.environ['PATH']}",
            CARGO_TARGET_DIR=".target",
            STILRA_BENCH_PROFILE="release",
            RECIPE_FAIL=failure,
        )
        result = subprocess.run(
            [
                "just",
                "--justfile",
                str(REPOSITORY / ".justfile"),
                "--working-directory",
                str(root),
                "bench-stress",
                *args,
            ],
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )
        calls = [
            json.loads(line) for line in (root / "calls.jsonl").read_text().splitlines()
        ]
        bins = (
            ["stilra-wm", "wm-bench", "stilra-profile"]
            if hidden
            else ["stilra-wm", "stilra", "wm-bench", "stilra-profile", "stilra-panel"]
        )
        expected = [
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "--profile",
            "release",
            *PACKAGES,
        ]
        for binary in bins:
            expected += ["--bin", binary]
        assert calls[0] == expected, calls
        if failure != "release":
            assert calls[1] == [
                "cargo",
                "build",
                "--quiet",
                "--locked",
                "-p",
                "stilra-bench",
            ], calls
        if not failure:
            assert result.returncode == 0, result.stderr
            assert calls[2] == [
                "sandbox",
                "--bench",
                ".target/debug/stilra-bench",
                "bench-stress",
                ".target/release",
                *args,
            ], calls
        else:
            assert result.returncode != 0, result
        rows = [
            json.loads(line)
            for line in (root / ".target/logs/command-metrics.jsonl")
            .read_text()
            .splitlines()
        ]
        expected_phases = ["stress-release-build", "stress-tool-build", "bench-stress"]
        count = {"release": 1, "tool": 2, "": 3}[failure]
        assert (
            len(calls) == count
            and [row["phase"] for row in rows] == expected_phases[:count]
        ), rows
        assert [row["exit_code"] for row in rows] == [0] * (count - 1) + [
            23 if failure else 0
        ], rows


check()
check(hidden=True)
check(failure="release")
check(failure="tool")


def check_export():
    script = (
        (REPOSITORY / "nix/tests/stress.nix").read_text().split("testScript = ''", 1)[1]
    )
    parsed = ast.parse(textwrap.dedent(script.rsplit("'';", 1)[0]))
    commands = [
        ast.literal_eval(call.args[0])
        for call in ast.walk(parsed)
        if isinstance(call, ast.Call)
        and isinstance(call.func, ast.Attribute)
        and call.func.attr == "execute"
    ]
    assert len(commands) == 1, commands
    copy = """#!/usr/bin/env python3
import os, sys
from pathlib import Path
path = Path('copies')
count = int(path.read_text()) + 1 if path.exists() else 1
path.write_text(str(count))
if os.environ['EXPORT_FAIL'] == str(count):
    sys.exit(23)
os.execv(os.environ['REAL_CP'], [os.environ['REAL_CP'], *sys.argv[1:]])
"""
    for failure in ("", "1", "2"):
        with tempfile.TemporaryDirectory(prefix="export proof ") as name:
            root = Path(name)
            for directory in ("input/stress", "input/logs", "shared"):
                (root / directory).mkdir(parents=True)
            (root / "input/stress/manifest.json").write_text("{}")
            (root / "input/logs/build.log").write_text("diagnostics")
            executable(root / "bin/cp", copy)
            command = (
                commands[0]
                .replace(
                    "/home/stress/repository/.target", shlex.quote(str(root / "input"))
                )
                .replace("/tmp/shared", shlex.quote(str(root / "shared")))
            )
            environment = dict(
                os.environ,
                PATH=f"{root / 'bin'}:{os.environ['PATH']}",
                EXPORT_FAIL=failure,
                REAL_CP=shutil.which("cp"),
            )
            result = subprocess.run(
                ["bash", "-c", command],
                cwd=root,
                env=environment,
                capture_output=True,
                text=True,
                check=False,
            )
            assert result.returncode == (23 if failure else 0), result
            assert (root / "copies").read_text() == ("1" if failure == "1" else "2")
            if not failure:
                assert (root / "shared/stress/manifest.json").is_file()
                assert (
                    root / "shared/stress/runner-logs/build.log"
                ).read_text() == "diagnostics"


check_export()
