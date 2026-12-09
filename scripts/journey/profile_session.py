"""STILRA_PROFILE=1: segments land on disk while the session runs and a save covers all of it."""

import json
from pathlib import Path
import time
import zipfile

from visuals import deadline

CHURN = "while :; do printf '%s\\n' 0123456789abcdefghijklmnopqrstuvwxyz; done"


def segments(desktop):
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/profiles"
    return sorted(state.glob("session-*/seg-*.seg"))


def verify(desktop):
    began = time.monotonic_ns()
    desktop.step("repaint a terminal until the RAM buffer has filled and drained to disk")

    with desktop.launch(
        ["foot", "--maximized", "-a", "profile-session", "sh", "-c", CHURN],
        b"profile-session",
    ):
        with deadline("no session segment reached the disk", seconds=90):
            while not segments(desktop):
                time.sleep(0.5)

        desktop.step("save the whole session")
        known = set(Path(desktop.env["HOME"]).glob("stilra-profile-*.zip"))
        desktop.run("stilra-profile", "_rolling", "manual", "0")

    with deadline("save wrote no zip", seconds=60):
        while not (fresh := set(Path(desktop.env["HOME"]).glob("stilra-profile-*.zip")) - known):
            time.sleep(0.5)

    with zipfile.ZipFile(sorted(fresh)[-1]) as archive:
        names = archive.namelist()
        index = next(name for name in names if name.endswith("session-segments/index.json"))
        rows = json.loads(archive.read(index))
        status = json.loads(
            archive.read(next(n for n in names if n.endswith("/session.recording.json")))
        )
        data = json.loads(archive.read(next(n for n in names if n.endswith("/report.json"))))

    assert "hdr-report.txt" in names, names[:20]
    assert rows and any(name.endswith(".seg") for name in names), names[:20]
    assert status["enabled"] and status["segments"] >= len(rows) > 0, status
    # The session began before this journey step: the oldest segment predates it, so the zip
    # holds more than the window around the save.
    assert min(row["first_ns"] for row in rows) < began, (rows[0], began)
    assert not status["pruned_segments"], status
    # The report analyses the whole recorded span (minus anything pruned), not the dump window.
    span = data["session_span"]
    recorded = (max(row["last_ns"] for row in rows) - min(row["first_ns"] for row in rows)) / 1e9
    assert span and span["span_s"] >= recorded, (span, recorded)
    assert data["idle_budget"]["duration_s"] >= recorded, data["idle_budget"]["duration_s"]
    assert span["segments_read"] + span["segments_in_trace"] >= len(rows), span
    assert any(name.endswith("/wm.trace.json") for name in names), names[:20]
