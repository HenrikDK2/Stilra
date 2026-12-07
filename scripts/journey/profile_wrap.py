"""Verify rolling compositor memory through the real keyboard path."""

import json
import socket
import subprocess
import time
from pathlib import Path

KEY_ESC = 1  # Linux input event code used by the virtual keyboard.


def verify(desktop):
    desktop.step("wrap the rolling profile twice and compare compositor residency")
    runtime = Path(desktop.env["XDG_RUNTIME_DIR"])
    endpoint = runtime / f"{desktop.env['WAYLAND_DISPLAY']}.profile"
    first = desktop.home / "profile-first"
    second = desktop.home / "profile-second"
    stopped = desktop.home / "profile-stopped"

    def command(message):
        control.sendto(message.encode(), str(endpoint))
        return control.recv(4096).decode()

    def capture(folder):
        assert command(f"dump {folder}") == f"ok {folder}"
        session = json.loads((folder / "session.json").read_text())
        trace = json.loads((folder / "wm.trace.json").read_text())
        assert trace["overwrittenEvents"] == session["overwritten_events"]
        events = trace["traceEvents"]
        keys = [
            event
            for event in events
            if event["name"] == "key-dispatch" and event["args"]["arg1"] == KEY_ESC
        ]
        assert session["overwritten_events"] > 0 and keys, session
        last_key = keys[-1]["ts"]
        # Match the event-loop dispatch containing input from the wrap batch.
        # Other clients and timers can move the oldest retained handler span.
        dispatch = next(
            event
            for event in reversed(events)
            if event["name"] == "event-handler"
            and event["tid"] == keys[-1]["tid"]
            and event["ts"] <= last_key <= event["ts"] + event["dur"]
        )
        process = Path(f"/proc/{keys[-1]['pid']}/smaps_rollup")
        resident = next(
            line for line in process.read_text().splitlines() if line.startswith("Rss:")
        )

        return (
            session["overwritten_events"],
            keys[0]["ts"],
            dispatch["ts"],
            int(resident.split()[1]),
        )

    def wrap():
        # Each helper roundtrip drains the virtual keyboard requests before the next batch.
        for _ in range(24):
            desktop.key(*(("Escape",) * 128))

    def verify_loss():
        desktop.step("report the overwritten history from a rolling dump")
        profiles = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/profiles"
        before = set(profiles.glob("*/report.json"))
        subprocess.run(
            ["stilra-profile", "_rolling", "manual", str(time.monotonic_ns() - 10_000_000_000)],
            env=desktop.env,
            check=True,
            timeout=30,
        )
        (report,) = set(profiles.glob("*/report.json")) - before
        data = json.loads(report.read_text())
        assert data["frame_outcome"] == "inconclusive"
        coverage = data["coverage"]["frames"]
        assert coverage["status"] == "partial" and coverage["loss"]["overwritten"] > 0, coverage

    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as control:
        control.bind(str(runtime / "profile-test"))
        assert command("start") == "ok"

        try:
            wrap()
            assert not first.exists()
            old_count, old_time, old_dispatch, old_rss = capture(first)
            wrap()
            new_count, new_time, new_dispatch, new_rss = capture(second)
            assert new_count > old_count and new_time > old_time
            assert new_dispatch > old_dispatch
            assert new_rss <= old_rss + 4096, (old_rss, new_rss)
            verify_loss()
            assert command("stop") == "ok"
            frozen = capture(stopped)[:3]
            desktop.key(*(("Escape",) * 32))
            assert capture(stopped)[:3] == frozen
        finally:
            command_after_test = "start" if "WM_PROFILE" in desktop.env else "stop"
            assert command(command_after_test) == "ok"
