"""Verify optional stack evidence in the terminal profiling journey."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import sysconfig
from tempfile import TemporaryDirectory


def verify(desktop, proof):
    desktop.step("record stack capabilities from a real terminal")
    subprocess.run(
        ["foot", "sh", "-ec", 'stilra-profile record 0.05s --perf > "$1"', "sh", proof],
        env=desktop.env,
        check=True,
        timeout=30,
    )
    directory = Path(proof.read_text().strip())
    report = json.loads((directory / "report.json").read_text())
    accepted = {row["file"] for row in report["evidence"]["accepted"]}
    assert "stacks.evidence.json" in accepted, report["evidence"]
    coverage = json.loads((directory / "stacks.evidence.json").read_text())["coverage"]
    assert coverage["kernel_stacks"]["status"] == "unavailable", coverage
    status = json.loads((directory / "perf-status.json").read_text())

    for source in ("cpu", "off_cpu"):
        assert coverage[source]["status"] in ("partial", "unavailable"), coverage

        if status["sources"][source]["status"] == "unavailable":
            assert coverage[source]["reason"], coverage

    if shutil.which("readelf"):
        desktop.step("reject split symbols from a different build")
        verify_build_id(desktop.home)


def verify_build_id(home):
    from stilra_profile.perf import checked_debug, elf_id

    executable = Path(sys.executable).resolve()
    unrelated = Path(sysconfig.get_config_var("LIBDIR")) / sysconfig.get_config_var("LDLIBRARY")
    build_id = elf_id(executable)
    assert build_id and elf_id(unrelated) and elf_id(unrelated) != build_id, (executable, unrelated)

    with TemporaryDirectory(dir=home) as directory:
        root = Path(directory)
        candidate = root / ".build-id" / build_id[:2] / (build_id[2:] + ".debug")
        candidate.parent.mkdir(parents=True)
        candidate.symlink_to(unrelated)
        assert checked_debug(build_id, [root]) == (None, [str(candidate)])
        candidate.unlink()
        candidate.symlink_to(executable)
        assert checked_debug(build_id, [root]) == (executable, [])


def verify_injections(directory, expectations):
    """Check named, producer-triggered work after real input in both contexts."""
    document = json.loads((directory / "stacks.evidence.json").read_text())
    data = document["summary"]
    evidence = document["records"]

    for expected in expectations:
        component = expected["component"]
        rows = [
            item
            for item in data["windows"]
            if item["window"].get("frame_id") == expected["frame_id"]
        ]
        assert rows, expected

        for kind, name in (
            ("stack-cpu", expected["inline_leaf"]),
            ("stack-off_cpu", expected["lock"]),
        ):
            candidates = [
                stack
                for row in rows
                for thread in row["threads"]
                if thread["component"] == component and thread["kind"] == kind
                for stack in thread["stacks"]
            ]
            assert any(name in frame for stack in candidates for frame in stack["frames"]), (
                expected,
                kind,
                candidates,
            )

        assert any(
            sample["kind"] == "stack-cpu"
            and sample["pid"] == expected["pid"]
            and row["window"]["timestamp_ns"]
            <= sample["timestamp_ns"]
            < row["window"]["timestamp_ns"] + row["window"]["duration_ns"]
            and sample["args"]["frames"]
            and sample["args"]["frames"][-1]["inline"]
            and expected["inline_leaf"] in sample["args"]["frames"][-1]["function"]
            for sample in evidence
            for row in rows
        ), expected

        assert any(
            row["pid"] == expected["pid"]
            and stack["weight"] == expected["held_bytes"]
            and expected["allocation"] in stack["frames"][-1]
            for row in data["heap"]["processes"]
            for stack in row["held_bytes"]
        ), expected
