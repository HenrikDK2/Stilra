"""Verify an owner recording around the real terminal interaction."""

from contextlib import ExitStack, contextmanager
import json
from pathlib import Path
import os
import select
import shutil
import subprocess
import sys
import time
import zipfile

from directory_events import DirectoryEvents, MOVED_TO
from profile_stacks import verify as verify_profile_stacks
from profile_frames import verify as verify_frames
from visuals import BLUE, deadline


@contextmanager
def terminal_profile(desktop):
    root = Path(__file__).resolve().parents[2]
    env = desktop.env
    command = ["stilra-profile"]
    profiles = Path(env["XDG_STATE_HOME"]) / "stilra/profiles"

    def profile(*args):
        return subprocess.check_output([*command, *args], env=env, text=True).strip()

    desktop.step("start a profile before typing in real terminals")
    profiles.mkdir(mode=0o700, parents=True, exist_ok=True)

    with DirectoryEvents(profiles, MOVED_TO) as events, ExitStack() as clients:
        folder = Path(profile("start", "--workload", "terminal-interaction"))

        try:
            assert profile("status") == str(folder)
            yield
            desktop.step("save the whole session so far with the profile key")
            # Needs STILRA_PROFILE=1 (case_env.py): otherwise the key opens a 30 s window that
            # starts after the interaction and stops recording when saved.
            assert desktop.env.get("STILRA_PROFILE") == "1", "terminal needs a session profile"
            desktop.key("Super+Shift+F12")
            captured = {}
            events_seen = []

            for name in events.names(timeout=15):
                events_seen.append(name)
                path = profiles / os.fsdecode(name)
                captured[name.startswith(b"auto-")] = (path / "report.md").read_text()

                if len(captured) == 2:
                    break

            assert "Profile dump shortcut" in captured.get(False, ""), captured.keys()
            manual = [name for name in events_seen if not name.startswith(b"auto-")]
            dumped = profiles / os.fsdecode(manual[0])
            pattern = f"stilra-profile-*-{dumped.name[-6:]}.zip"
            wait_until = time.monotonic() + 15

            while not list(Path(env["HOME"]).glob(pattern)):
                assert time.monotonic() < wait_until, "dump shortcut wrote no zip in $HOME"
                time.sleep(0.2)

            assert "exceeded four refresh periods" in captured.get(True, ""), captured.keys()
            desktop.step("keep a real foot client mapped through the final sample")
            clients.enter_context(
                desktop.launch(["foot", "-a", "foot-memory"], rb'app_id=Some\("foot-memory"\)')
            )
            # Vulkan staging keeps its burst capacity until 3 s of quiet, then samples must show
            # the 512 KiB floor before the profile stops.
            time.sleep(5)
        finally:
            finished = profile("stop")

    desktop.step("inspect and regenerate the terminal profile")
    assert Path(finished) == folder
    assert profile("status") == "inactive"
    archives = sorted(Path(env["HOME"]).glob(f"stilra-profile-*-{folder.name[-6:]}.zip"))
    assert archives, "stop wrote no upload zip in $HOME"
    assert all(oct(path.stat().st_mode & 0o777) == "0o600" for path in archives)

    with zipfile.ZipFile(archives[-1]) as upload:
        entries = set(upload.namelist())

    for name in ("wm.trace.json", "frames.jsonl", "capture.json", "report.json"):
        assert f"{folder.name}/{name}" in entries, sorted(entries)

    assert any(name.startswith("logs/") for name in entries), sorted(entries)
    assert "system/system.txt" in entries, sorted(entries)
    assert folder.parent == Path(env["XDG_STATE_HOME"]) / "stilra/profiles"
    wm_export = json.loads((folder / "wm.trace.json").read_text())
    wm = wm_export["traceEvents"]
    merged = json.loads((folder / "trace.json").read_text())["traceEvents"]
    span = next(
        event
        for event in wm
        if event.get("ph") in ("X", "B") and not event["name"].startswith("gpu-")
    )
    assert span in merged
    names = {event["name"] for event in wm}
    assert {"commit-schedule", "prepare-draw"} <= names, names
    dispatches = {round(event["ts"] * 1000) for event in wm if event["name"] == "key-dispatch"}
    deliveries = [event for event in wm if event["name"] == "key-delivery-surface"]
    assert deliveries and all(event["args"]["arg3"] in dispatches for event in deliveries)
    assert len(merged) > len(wm)
    assert any(event.get("ph") == "C" and event["name"] == "Process resources" for event in merged)
    result = json.loads((folder / "report.json").read_text())
    assert result["overwritten_events"]["wm.trace.json"] == wm_export["overwrittenEvents"]
    assert result["session"]["renderer"] == env["STILRA_HEADLESS_RENDERER"], result["session"]
    assert result["outputs"] and result["worst_frames"]
    cadence = result["cadence"]["rates"]
    assert cadence and cadence[0]["refresh_hz"] > 0, cadence
    assert "## Presentation cadence" in (folder / "report.md").read_text()

    if result["session"]["renderer"] == "vulkan":
        passes = result["gpu_passes"]
        assert (
            sum(
                row["share_percent"] for name, row in passes.items() if name.startswith("gpu-blur-")
            )
            > 0
        ), passes
        assert any(event["name"] == "gpu-done" for event in wm)
        assert any(event.get("cat") == "Vulkan" for event in merged)

    assert any(row["per_second"].get("commit", 0) > 0 for row in result["costly_clients"])
    attribution = result["attribution"]
    assert attribution["wake_handler_ns_by_poll_token"]
    links = attribution["keyboard_input"]["latest_candidates"]
    assert any(row["dispatch_ns"] <= row["delivery_ns"] <= row["commit_ns"] for row in links)
    frames = [json.loads(line) for line in (folder / "frames.jsonl").read_text().splitlines()]
    verify_frames(desktop, result, frames)
    assert {row["output"] for row in frames} == {
        row["name"] for row in result["session"]["outputs"]
    }
    stage_names = "compose damage blur shadow scale icc upload record submit fence flip feedback"
    extra_stages = "capture timer_late gpu flip_event frame_callbacks commit_ready"
    stages = set(f"{stage_names} {extra_stages}".split())
    assert all(stages <= row["stages_ns"].keys() for row in frames)
    assert any(
        row["miss_reason"] == "compose_over_budget"
        and row["stages_ns"]["compose"] >= row["refresh_ns"]
        for row in frames
    )
    assert any(row["primary_cause"] == "wm-cpu" for row in frames)
    assert result["frame_misses"].keys() == {row["output"] for row in frames}
    assert any(row["commits"] > 0 for row in result["surfaces"]), result["surfaces"]
    assert any(
        surface["commit_received_ns"] <= surface["commit_applied_ns"] <= row["frame_ns"]
        for row in frames
        for surface in row["surfaces"]
        if surface["commit_received_ns"] is not None
    )
    assert any(row["stages_ns"]["commit_ready"] is not None for row in frames)
    assert result["apps"], result["surfaces"]
    assert any(row["name"] == "wm" for row in result["processes"]), result["processes"]
    desktop.step("attribute compositor and terminal memory in the recording")
    memory = result["memory"]
    assert any(row["source"] == "Heap / anonymous" for row in memory["overall"]), memory
    process_names = {row["name"] for row in memory["processes"]}
    assert "foot" in process_names, process_names
    assert any(row["source"] == "Profiler ring entries" for row in memory["diagnostics"]), memory
    canvas = "Vulkan canvas" if result["session"]["renderer"] == "vulkan" else "Software canvas"
    assert any(row["source"] == canvas and row["peak"] > 0 for row in memory["owners"]), memory

    if canvas == "Vulkan canvas":
        desktop.step("verify Vulkan keeps only warm staging after releasing excess uploads")

        for row in memory["owners"]:
            if row["source"] == "Software canvas":
                assert row["first"] == 0, row

        staging = [row for row in memory["owners"] if row["source"] == "Vulkan upload staging"]
        assert staging, memory
        assert all(row["last"] == 512 * 1024 for row in staging), staging

    assert "## Memory" in (folder / "report.md").read_text()
    findings = result["findings"]
    assert findings and findings[0]["cause"] == "compose_over_budget", findings
    assert profile("report", folder) == str(folder)
    assert json.loads((folder / "report.json").read_text()) == result
    report_lines = (folder / "report.md").read_text().splitlines()
    # Deliberate profiler growth (idle budget, memory, pacing, HDR sections) took the report from
    # <300 to ~540 lines on 2026-12-09; owner reports run 400-700. The cap still catches runaways.
    assert len(report_lines) < 700, f"report.md has {len(report_lines)} lines\n" + "\n".join(
        line for line in report_lines if line.startswith("#")
    )
    print(result["findings"][0]["evidence"], flush=True)

    sys.path.insert(0, str(root / "libs/support/profile"))

    try:
        from stilra_profile.session import Session
    finally:
        sys.path.pop(0)

    session = Session(env)
    verify_gate(desktop, command, folder)
    desktop.step("verify the next injected stall stays inside the auto-dump cooldown")
    desktop.key("Super+2")

    def empty_workspace(frame):
        return frame.pixel(frame.width // 3, frame.height // 2) == BLUE

    with deadline("workspace did not clear before the cooldown check"):
        desktop.until_frame(empty_workspace)

    session.request("start")

    with deadline("terminal did not repaint after arming the cooldown check"):
        desktop.until_frame(
            lambda frame: not empty_workspace(frame), trigger=lambda: desktop.key("Super+Return")
        )

    limited = session.capture_path()
    session.request(f"dump {limited}")
    desktop.key("Super+d")
    trace = json.loads((limited / "wm.trace.json").read_text())["traceEvents"]
    names = {event["name"] for event in trace}
    assert "compose-test-stall" in names and "profile-auto-trigger" not in names, names

    desktop.step("record guided phases while switching real workspaces")
    guided = guided_run(command, env, "scenario", desktop, moves=True)
    phases = json.loads((guided / "report.json").read_text())["phases"]
    assert len(phases) == 5 and not any(row.get("unavailable") for row in phases), phases

    desktop.step("bisect live scale and verify the configured value returns")
    config = Path(env["XDG_CONFIG_HOME"]) / "stilra/config"
    saved = config.read_bytes()
    comparison = guided_run(command, env, "bisect", desktop, moves=False)

    for mode, scale in (("scale", 1.0), ("baseline", 1.15)):
        outputs = json.loads((comparison / mode / "session.json").read_text())["outputs"]
        assert outputs[0]["scale"] == scale, outputs

    session.request(f"dump {limited}")
    restored = json.loads((limited / "session.json").read_text())["outputs"]
    assert restored[0]["scale"] == 1.15 and config.read_bytes() == saved
    session.request("stop")

    desktop.step("record from a real terminal using the session PATH")
    proof = desktop.home / "terminal-profile"
    subprocess.run(
        ["foot", "sh", "-ec", 'stilra-profile record 0.01s --no-perf > "$1"', "sh", proof],
        env=env,
        check=True,
        timeout=30,
    )
    timed = Path(proof.read_text().strip())
    assert timed.parent == profiles and (timed / "report.md").is_file(), timed
    verify_profile_stacks(desktop, proof)

    desktop.step("exhaust shared trace lanes and reject incomplete timing evidence")
    session.request("start")
    session.request("marker 0")
    before = set(profiles.iterdir())
    subprocess.run(
        [*command, "_rolling", "manual", str(time.monotonic_ns() - 10_000_000_000)],
        env=env,
        check=True,
        timeout=30,
    )
    (lost,) = set(profiles.iterdir()) - before
    coverage = json.loads((lost / "report.json").read_text())["coverage"]["frames"]
    assert coverage["status"] == "partial" and coverage["loss"]["lane_exhausted"] >= 1, coverage
    session.request("stop")


def verify_gate(desktop, command, baseline):
    desktop.step("compare a clean profile pair and reject a known frame regression")
    candidate = desktop.home / "candidate-profile"
    shutil.copytree(baseline, candidate)

    def gate(code):
        run = subprocess.run(
            [*command, "gate", baseline, candidate, "--min-frames", "1"],
            env=desktop.env,
            check=False,
            capture_output=True,
            timeout=30,
        )
        assert run.returncode == code, (run.stdout, run.stderr)

        return json.loads(run.stdout)

    def regenerate():
        subprocess.run(
            [*command, "report", candidate],
            env=desktop.env,
            check=True,
            stdout=subprocess.DEVNULL,
            timeout=30,
        )

    assert gate(0)["status"] == "pass"
    frames = candidate / "frames.jsonl"
    events = [json.loads(row) for row in frames.read_text().splitlines()]

    for row in events:
        row["duration_ns"] = 2 * (row.get("duration_ns") or row["stages_ns"].get("compose") or 1)

    frames.write_text("".join(json.dumps(row) + "\n" for row in events))
    regenerate()
    assert gate(1)["status"] == "regression"

    desktop.step("reject a different output scale and a foreign producer clock")
    session_file = candidate / "session.json"
    session = json.loads(session_file.read_text())
    original = session_file.read_text()
    session["outputs"][0]["scale"] = 1.0
    session_file.write_text(json.dumps(session))
    regenerate()
    assert "incompatible session outputs" in gate(2)["reasons"]
    session_file.write_text(original)

    producer_file = candidate / "wm.trace.json"
    producer = json.loads(producer_file.read_text())
    producer["profile"]["clock_domain"] = "foreign-clock"
    producer_file.write_text(json.dumps(producer))
    regenerate()
    assert any("clock or schema mismatch" in reason for reason in gate(2)["reasons"])


def guided_run(command, env, mode, desktop, *, moves):
    with subprocess.Popen(
        [*command, mode, "--step"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        env=env,
    ) as process:
        try:
            for index in range(5):
                assert select.select([process.stdout], [], [], 30)[0], mode
                assert b"Press Enter when done" in process.stdout.readline(), mode

                if moves and index == 1:
                    desktop.pointer("move 120 380")

                if moves and index == 4:
                    desktop.key("Super+1")

                process.stdin.write(b"\n")
                process.stdin.flush()

            output, _ = process.communicate(timeout=30)
            assert process.returncode == 0, mode
            return Path(os.fsdecode(output.splitlines()[-1]))
        finally:
            if process.poll() is None:
                process.terminate()
