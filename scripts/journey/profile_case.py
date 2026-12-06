"""Verify an owner recording around the real terminal interaction."""

from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys


@contextmanager
def terminal_profile(desktop):
    root = Path(__file__).resolve().parents[2]
    env = {**desktop.env, "PYTHONPATH": str(root / "libs/support/profile")}
    command = [sys.executable, root / "packages/wm/stilra-profile/cli.py"]

    def profile(*args):
        return subprocess.check_output([*command, *args], env=env, text=True).strip()

    desktop.step("start a profile before typing in real terminals")
    folder = Path(profile("start", "--no-perf"))

    try:
        assert profile("status") == str(folder)
        yield
    finally:
        finished = profile("stop")

    desktop.step("inspect and regenerate the terminal profile")
    assert Path(finished) == folder
    assert profile("status") == "inactive"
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
    dispatches = {round(event["ts"] * 1000) for event in wm if event["name"] == "key-dispatch"}
    deliveries = [event for event in wm if event["name"] == "key-delivery-surface"]
    assert deliveries and all(event["args"]["arg3"] in dispatches for event in deliveries)
    assert len(merged) > len(wm)
    assert any(event.get("ph") == "C" and event["name"] == "Process resources" for event in merged)
    result = json.loads((folder / "report.json").read_text())
    assert result["overwritten_events"]["wm.trace.json"] == wm_export["overwrittenEvents"]
    assert result["session"]["renderer"] == env["STILRA_HEADLESS_RENDERER"], result["session"]
    assert result["outputs"] and result["worst_frames"]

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
    findings = result["findings"]
    assert findings and findings[0]["cause"] == "compose_over_budget", findings
    assert profile("report", folder) == str(folder)
    assert json.loads((folder / "report.json").read_text()) == result
    assert len((folder / "report.md").read_text().splitlines()) < 300
    print(result["findings"][0]["evidence"], flush=True)
