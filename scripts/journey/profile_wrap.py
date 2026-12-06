"""Verify rolling compositor memory through the real keyboard path."""

import json
import socket
from pathlib import Path

from visuals import config_edit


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
        keys = [event for event in events if event["name"] == "key-dispatch"]
        dispatch = [event for event in events if event["name"] == "event-handler"]
        assert session["overwritten_events"] > 0 and keys and dispatch, session
        process = Path(f"/proc/{keys[-1]['pid']}/smaps_rollup")
        resident = next(
            line for line in process.read_text().splitlines() if line.startswith("Rss:")
        )

        return (
            session["overwritten_events"],
            keys[0]["ts"],
            dispatch[0]["ts"],
            int(resident.split()[1]),
        )

    def binding(config):
        return config + "\nkeybinds {\n Mod+F10 = profile toggle\n}\n"

    def wrap():
        # Each helper roundtrip drains the virtual keyboard requests before the next batch.
        for _ in range(24):
            desktop.key(*(("Escape",) * 128))

    with config_edit(desktop, binding), socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as control:
        control.bind(str(runtime / "profile-test"))
        assert command("stop") == "ok"
        desktop.key("Super+F10")

        try:
            wrap()
            assert not first.exists()
            old_count, old_time, old_dispatch, old_rss = capture(first)
            wrap()
            new_count, new_time, new_dispatch, new_rss = capture(second)
            assert new_count > old_count and new_time > old_time
            assert new_dispatch == old_dispatch
            assert new_rss <= old_rss + 4096, (old_rss, new_rss)
            desktop.key("Super+F10")
            frozen = capture(stopped)[:3]
            desktop.key(*(("Escape",) * 32))
            assert capture(stopped)[:3] == frozen
        finally:
            command_after_test = "start" if "WM_PROFILE" in desktop.env else "stop"
            assert command(command_after_test) == "ok"
