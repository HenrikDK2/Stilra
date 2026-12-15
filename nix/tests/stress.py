"""Run the real branch stress pipeline in an offline, four-core NixOS guest."""

import json
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path

from stress_memory import memory_evidence
from stress_timing import command_phases, phase, runner_phases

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
HIDDEN_WORKLOAD = ["--hidden-workspace", "--windows", "20", "--size", "640x360", "--scale", "1"]
HIDDEN_PHASES = [
    "empty baseline",
    "show windows",
    "hide workspace",
    "hidden idle",
    "return workspace",
    "destroy windows",
    "final baseline",
]


def command(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def verify_shell_seed(seed, results):
    with phase(results, "verify-shell-seed"):
        paths = set()
        for selected in ("main", "head"):
            outputs = (seed / f"bash-{selected}").read_text().splitlines()
            assert outputs and all(Path(path).parent == Path("/nix/store") for path in outputs)
            assert any((Path(path) / "bin/bash").is_file() for path in outputs), outputs
            paths.update(outputs)
        closure = command("nix-store", "--query", "--requisites", *sorted(paths)).splitlines()
        assert closure, paths
        command("nix-store", "--verify-path", *closure)
        print(f"stress-vm: verified interactive shells {sorted(paths)}; {len(closure)} paths")


def hidden_evidence(captures):
    path = captures / "hidden-workspace.json"
    data = json.loads(path.read_text())
    assert data["schema_version"] == 1 and data["mode"] == "hidden-workspace", data
    assert data["status"] == "complete" and data["errors"] == [], data
    assert data["failed_stage"] is None and data["requested_windows"] == 20, data
    assert data["shown_workspace"] == 1 and data["hidden_workspace"] == 2, data
    assert data["completed_phases"] == HIDDEN_PHASES, data
    clients, exited = data["client_pids"], data["exited_client_pids"]
    assert len(clients) == len(set(clients)) == 20, clients
    assert all(type(pid) is int and pid > 0 for pid in clients), clients
    assert len(exited) == 20 and set(exited) == set(clients), (clients, exited)
    observations = data["observations"]
    assert [row["stage"] for row in observations] == HIDDEN_PHASES, observations
    by_stage = {row["stage"]: row for row in observations}
    for stage in ["empty baseline", "destroy windows", "final baseline"]:
        assert by_stage[stage]["windows"] == [], by_stage[stage]
        assert by_stage[stage]["workspace"] == 1, by_stage[stage]
        assert by_stage[stage]["focus"] == 0, by_stage[stage]
    shown = by_stage["show windows"]
    identities = {window["id"] for window in shown["windows"]}
    assert len(identities) == 20 and min(identities) > 0, shown
    for stage in ["show windows", "hide workspace", "hidden idle", "return workspace"]:
        row = by_stage[stage]
        assert len(row["windows"]) == 20, row
        assert {window["id"] for window in row["windows"]} == identities, row
        assert row["windows"] == shown["windows"], row
        assert all(window["workspace"] == 1 for window in row["windows"]), row
        expected = 2 if stage in {"hide workspace", "hidden idle"} else 1
        assert row["workspace"] == expected, row
        if expected == 1:
            assert row["focus"] == shown["focus"] and row["focus"] in identities, row
        else:
            assert row["focus"] == 0, row
    assert all(type(row["frame"]) is int and row["frame"] >= 0 for row in observations), (
        observations
    )
    confirmations = data["scene_confirmations"]
    assert [row["stage"] for row in confirmations] == ["hide workspace", "return workspace"]
    for row in confirmations:
        assert type(row["start_ns"]) is int and type(row["end_ns"]) is int, row
        assert 0 <= row["start_ns"] <= row["end_ns"], row
        assert row["basis"] == "key send to confirmed headless scene, including dump overhead"
    renderer = data["renderer"]
    assert renderer["requested_mode"] == "software" and renderer["requested_render_node"] is None
    assert renderer["hardware_verified"] is False and renderer["software_observed"] is True
    assert renderer["observed_device"].strip() and renderer["observed_driver"].strip(), renderer
    assert renderer["error"] is None and renderer["selection_records"], renderer
    assert renderer["evidence_source"] == "hidden-workspace.wm.log", renderer
    log = captures / "hidden-workspace.wm.log"
    text = log.read_text()
    assert all(line in text for line in renderer["selection_records"]), renderer
    return [path, log]


def verify_run(directory, reference, revision, workload, run):
    hidden = "--hidden-workspace" in workload
    assert run["success"] and run["exit_code"] == 0 and run["error"] is None, run
    console = directory / run["console_log"]
    assert not re.search(r"error \(ignored\):.*bash-interactive", console.read_text()), console
    assert run["command"][:3] == ["nix", "develop", "."], run
    assert "STILRA_BENCH_PROFILE=release" in run["command"], run
    assert run["command"][-len(workload) - 4 :] == [
        "just",
        "bench-stress",
        *workload,
        "--out",
        f".target/stress/run-{run['index']:03}",
    ], run
    assert run["harness_log"] and run["captures"], run
    harness = (directory / run["harness_log"]).read_text()
    assert re.search(r"bench slot \d+: cpus [\d,]+, waited ", harness), harness
    if not hidden:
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
    artifacts = [traces[0], frames, report_path, directory / run["harness_log"], console]
    if hidden:
        artifacts.extend(hidden_evidence(captures))
        artifacts.extend(memory_evidence(traces[0].parent, report, HIDDEN_PHASES))
    elif reference == "HEAD":
        artifacts.extend(memory_evidence(traces[0].parent, report))
    artifacts.extend(command_phases(directory / f"run-{run['index']:03}", reference == "HEAD"))
    return artifacts


def verify(directory, reference, revision, workloads):
    manifest = json.loads((directory / "manifest.json").read_text())
    assert manifest["requested_ref"] == reference, manifest
    assert manifest["resolved_revision"] == revision, manifest
    assert manifest["profile"] == "release", manifest
    assert manifest["state"] == "complete" and manifest["error"] is None, manifest
    assert manifest["runs_requested"] == len(workloads) == len(manifest["runs"]), manifest
    expected = [{"recipe": "bench-stress", "args": workload} for workload in workloads]
    if len(workloads) == 1:
        assert manifest["schema_version"] == 1 and manifest["workload"] == expected[0], manifest
    else:
        assert manifest["schema_version"] == 2 and manifest["workload"] is None, manifest
        assert manifest["workloads"] == expected and manifest["runs_per_workload"] == 1, manifest
    artifacts = []
    for index, (workload, run) in enumerate(zip(workloads, manifest["runs"], strict=True), 1):
        assert run["index"] == index, run
        if len(workloads) > 1:
            assert run["workload_index"] == index and run["workload"] == expected[index - 1], run
        with phase(directory.parent, "verify-workload", f"{reference}:{index}"):
            artifacts.extend(verify_run(directory, reference, revision, workload, run))
    with phase(directory.parent, "verify-archive", reference):
        with zipfile.ZipFile(directory.with_suffix(".zip")) as archive:
            assert archive.testzip() is None
            assert json.loads(archive.read(f"{directory.name}/manifest.json")) == manifest
            for path in artifacts:
                member = f"{directory.name}/{path.relative_to(directory).as_posix()}"
                assert archive.read(member) == path.read_bytes(), member
    runner_phases(directory, len(workloads))
    assert not Path(manifest["worktree"]).exists(), manifest["worktree"]
    print(
        f"stress-vm: {reference} {revision}: "
        f"{len(workloads)} release workloads, captures and ZIP verified",
        flush=True,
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
    results = repository / ".target/stress"
    with phase(results, "prepare-repository"):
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
    verify_shell_seed(seed, results)
    batch = results / "head-workloads.json"
    batch.write_text(json.dumps([WORKLOAD, HIDDEN_WORKLOAD]))
    for reference, selected, workloads, args in [
        ("main", "main", [WORKLOAD], ["--", *WORKLOAD]),
        ("HEAD", "head", [WORKLOAD, HIDDEN_WORKLOAD], ["--workloads", str(batch)]),
    ]:
        before = set(results.glob("*/manifest.json"))
        with phase(results, "invoke", reference):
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
                    *args,
                ],
                cwd=repository,
                check=True,
            )
        added = set(results.glob("*/manifest.json")) - before
        assert len(added) == 1, added
        verify(added.pop().parent, reference, (seed / selected).read_text().strip(), workloads)
        assert command("git", "status", "--porcelain", cwd=repository) == ""
        worktrees = command("git", "worktree", "list", "--porcelain", cwd=repository)
        assert worktrees.count("worktree ") == 1, worktrees
        assert command("git", "for-each-ref", "refs/stilra/stress/", cwd=repository) == ""


if __name__ == "__main__":
    main(Path(sys.argv[1]))
