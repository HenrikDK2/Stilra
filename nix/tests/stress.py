"""Run the real branch stress pipeline in an offline, four-core NixOS guest."""

import json
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path

from stress_memory import memory_evidence

WORKLOAD = [
    "--windows",
    "1",
    "--firefox",
    "0",
    "--files",
    "0",
    "--terminals",
    "0",
    "--rounds",
    "0",
    "--size",
    "320x240",
    "--scale",
    "1",
]


def command(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def verify(directory, reference, revision):
    manifest = json.loads((directory / "manifest.json").read_text())
    assert manifest["requested_ref"] == reference, manifest
    assert manifest["resolved_revision"] == revision, manifest
    assert manifest["profile"] == "release", manifest
    assert manifest["state"] == "complete" and manifest["error"] is None, manifest
    assert manifest["runs_requested"] == 1 and len(manifest["runs"]) == 1, manifest
    assert manifest["workload"] == {"recipe": "bench-stress", "args": WORKLOAD}, manifest
    run = manifest["runs"][0]
    assert run["success"] and run["exit_code"] == 0 and run["error"] is None, run
    assert run["command"][:3] == ["nix", "develop", "."], run
    assert "STILRA_BENCH_PROFILE=release" in run["command"], run
    assert run["harness_log"] and run["captures"], run
    harness = (directory / run["harness_log"]).read_text()
    assert re.search(r"bench slot \d+: cpus [\d,]+, waited ", harness), harness
    assert "1 windows (0 firefox, 0 files, 0 terminals, 1 fillers)" in harness, harness
    assert "bench-stress workload " in harness, harness
    assert "fillers had no keyboard enter" not in harness, harness
    captures = directory / run["captures"]
    traces = list(captures.rglob("wm.trace.json"))
    assert len(traces) == 1, traces
    trace = json.loads(traces[0].read_text())
    events = trace["traceEvents"] if isinstance(trace, dict) else trace
    names = {event.get("name") for event in events}
    assert {"surface-commit", "output-frame"} <= names, names
    frames = traces[0].with_name("frames.jsonl")
    rows = [json.loads(line) for line in frames.read_text().splitlines()]
    assert rows and all(row["frame_ns"] > 0 and isinstance(row["frame"], int) for row in rows)
    assert any((row["stages_ns"]["compose"] or 0) > 0 for row in rows), rows
    report_path = traces[0].with_name("report.json")
    report = json.loads(report_path.read_text())
    assert report["session"]["git_rev"] == revision, report["session"]
    assert traces[0].with_name("stress.md").is_file(), traces[0]
    artifacts = [traces[0], frames, report_path, directory / run["harness_log"]]
    if reference == "HEAD":
        artifacts.extend(memory_evidence(traces[0].parent, report))
    with zipfile.ZipFile(directory.with_suffix(".zip")) as archive:
        assert archive.testzip() is None
        assert json.loads(archive.read(f"{directory.name}/manifest.json")) == manifest
        for path in artifacts:
            member = f"{directory.name}/{path.relative_to(directory).as_posix()}"
            assert archive.read(member) == path.read_bytes(), member
    assert not Path(manifest["worktree"]).exists(), manifest["worktree"]
    print(
        f"stress-vm: {reference} {revision}: release workload, capture and ZIP verified", flush=True
    )


def main(seed):
    assert os.getuid() != 0, "exercise the ordinary unprivileged sandbox"
    assert {"WM_BENCH_SLOT", "WM_BENCH_SLOT_ACTIVE"}.isdisjoint(os.environ)
    siblings = {
        Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list").read_text().strip()
        for cpu in os.sched_getaffinity(0)
    }
    assert len(siblings) == 4 and all(core.isdigit() for core in siblings), siblings
    assert {path.name for path in Path("/sys/class/net").iterdir()} == {"lo"}
    origin = Path.home() / "origin.git"
    repository = Path.home() / "repository"
    command("git", "init", "--bare", str(origin))
    command(
        "git",
        "-C",
        str(origin),
        "fetch",
        str(seed / "repository.bundle"),
        "refs/remotes/origin/main:refs/heads/main",
        "HEAD:refs/heads/head",
    )
    command("git", "clone", "--branch", "head", str(origin), str(repository))
    expected_head = (seed / "head").read_text().strip()
    assert command("git", "rev-parse", "HEAD", cwd=repository) == expected_head
    results = repository / ".target/stress"
    for reference, selected in [("main", "main"), ("HEAD", "head")]:
        before = set(results.glob("*/manifest.json"))
        subprocess.run(
            [
                "nix",
                "develop",
                "--offline",
                "--no-write-lock-file",
                "-c",
                "just",
                "stress",
                reference,
                "--runs",
                "1",
                "--",
                *WORKLOAD,
            ],
            cwd=repository,
            check=True,
        )
        added = set(results.glob("*/manifest.json")) - before
        assert len(added) == 1, added
        verify(added.pop().parent, reference, (seed / selected).read_text().strip())
        assert command("git", "status", "--porcelain", cwd=repository) == ""
        worktrees = command("git", "worktree", "list", "--porcelain", cwd=repository)
        assert worktrees.count("worktree ") == 1, worktrees
        assert command("git", "for-each-ref", "refs/stilra/stress/", cwd=repository) == ""


if __name__ == "__main__":
    main(Path(sys.argv[1]))
