"""Verify the motion budget: a scripted 60 ev/s pointer burst over windows is counted per event."""

import json
from pathlib import Path
import time

import metrics
from drag_cadence import pointer_input
from visuals import deadline

BURST_S = 4
RATE = 60


def burst(desktop):
    """Alternate between two points at 60 events per second for BURST_S seconds."""
    with pointer_input(desktop) as send:
        begin = time.monotonic()

        for index in range(BURST_S * RATE):
            send(f"move {400 + 40 * (index % 2)} {300 + index % 7}")
            time.sleep(max(0.0, begin + (index + 1) / RATE - time.monotonic()))


def verify(desktop):
    profile = desktop.run
    directory = Path(profile("stilra-profile", "start", "--no-perf").decode().strip())

    desktop.step("pointer burst over a terminal window")

    with deadline("terminal did not map"):
        with desktop.launch(["foot", "--maximized", "-a", "profile-motion"], b"profile-motion"):
            desktop.until_frame(lambda frame: frame.pixel(960, 540) is not None)
            burst(desktop)

    profile("stilra-profile", "stop")
    data = json.loads((directory / "report.json").read_text())
    report = (directory / "report.md").read_text()
    motion = data["idle_motion"]

    assert motion, "report.json carries no idle_motion section"
    assert "## Idle budget: motion" in report, report

    totals = motion["totals"]
    assert totals["motion_events"] > 0, totals
    assert len(motion["windows"]) >= BURST_S - 1, motion["windows"]
    busy = [row for row in motion["windows"] if row["motion_per_s"]]
    assert busy and max(row["motion_per_s"] for row in busy) >= RATE / 2, busy
    assert all(row["frames_per_motion"] is not None for row in busy), busy
    assert totals["cpu_us_per_motion"] is not None and totals["cpu_us_per_motion"] > 0, totals
    assert totals["frames"] > 0, totals
    assert (
        totals["full_composes"] + totals["damaged_composes"] + totals["redraws_without_damage"]
        == totals["frames"]
    ), totals
    assert totals["cursor_paths"], f"no cursor path recorded: {totals}"
    assert totals["refusals"], f"no cursor-only refusal reason recorded: {totals}"

    metrics.record(
        motion_events=totals["motion_events"],
        motion_cpu_us=totals["cpu_us_per_motion"],
        motion_full_composes=totals["full_composes"],
        motion_damaged_composes=totals["damaged_composes"],
        motion_redraws_without_damage=totals["redraws_without_damage"],
    )
