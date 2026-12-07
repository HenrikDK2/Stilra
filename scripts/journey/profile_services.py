"""Verify service evidence from the private desktop journey."""

import json
from pathlib import Path
import tempfile
import time


EXPECTED = {
    "files-trash": {"files": ("files-enumerate", "files-stat", "files-thumbnail")},
    "lock": {"lock": ("lock-auth",)},
    "osd-power": {"osd": ("overlay-show", "overlay-menu-ready")},
    "panel-dashboard": {"panel": ("minute-clock-fire", "panel-clock")},
    "portal": {
        "wm-portal": ("portal-name-state", "portal-ensure", "screenshot-encode", "screenshot-write")
    },
    "screenshot-region": {"screenshot": ("screenshot-encode", "screenshot-write")},
    "wallpaper": {"wallpaper": ("wallpaper-prepare", "image-read", "image-decode")},
    "webrtc-share": {
        "wm": ("capture-ready",),
        "wm-portal": (
            "portal-start",
            "portal-picker-result",
            "pipewire-connect",
            "pipewire-bound",
            "portal-frame-ready",
            "pipewire-buffer-ready",
            "pipewire-published",
        ),
    },
}

MILESTONES = {
    "capture-ready",
    "minute-clock-fire",
    "overlay-show",
    "overlay-menu-ready",
    "pipewire-bound",
    "pipewire-buffer-ready",
    "pipewire-published",
    "portal-frame-ready",
    "portal-name-state",
    "portal-picker-result",
    "portal-start",
}


def prepare(root, env, cases):
    if "WM_PROFILE" not in env:
        return False

    if "panel-dashboard" in cases:
        env["WM_TEST_PANEL_CLOCK_FIRST_NS"] = "10000000"

    if "portal" in cases:
        from portal_cases import prepare_activation

        prepare_activation(root, env)
        return True

    return False


def retain_thumbnails(desktop, pid, folder, listed, trace):
    from files_fixture import fixture_png
    from stilra_profile.memory import summarize
    from stilra_profile.session import Session

    session = Session(desktop.env)
    endpoint = session.components()[pid]

    def snapshot(directory):
        session.request(f"dump {directory}", endpoint)
        document = json.loads(next(Path(directory).glob(f"*-{pid}.trace.json")).read_text())

        return [
            event | {"process_start_ticks": document["processStartTicks"]}
            for event in document["traceEvents"]
            if event["name"].startswith("memory:")
        ]

    desktop.step("retain new Files thumbnails through work and idle")
    desktop.key("Ctrl+2")
    desktop.region((430, 90, 580, 280), lambda shot: bytes((235, 21, 161)) * 8 in shot.data)

    with tempfile.TemporaryDirectory(dir=desktop.env["XDG_RUNTIME_DIR"]) as directory:
        baseline = time.monotonic_ns()
        snapshot(directory)

        for wave, color in enumerate(((47, 171, 37), (61, 93, 197))):
            (folder / f"zz-profile-{wave}.png").write_bytes(fixture_png(color))
            desktop.key("F5")
            listed(folder)
            desktop.region((430, 90, 580, 280), lambda shot: bytes(color) * 8 in shot.data)
            snapshot(directory)

        trace(b"files-idle timers=0")
        idle_start = time.monotonic_ns()
        snapshot(directory)
        events = [event for event in snapshot(directory) if event["ts"] * 1000 >= baseline]

    idle = [{"start_ns": idle_start, "end_ns": time.monotonic_ns()}]
    owner = next(
        row
        for row in summarize((), events, (), idle)["owners"]
        if row["pid"] == pid and row["source"] == "Thumbnail cache"
    )
    growth = owner["growth_by_phase"]
    assert growth["other"]["increases"] >= 2 and growth["other"]["net_bytes"] > 0, owner
    assert growth["idle"]["intervals"] >= 1 and growth["idle"]["net_bytes"] == 0, owner
    print(f"profile Files retained {growth['other']['net_bytes']} bytes across idle", flush=True)

    for path in folder.glob("zz-profile-*.png"):
        path.unlink()

    desktop.key("Ctrl+1", "F5", "Home")
    listed(folder)


def verify(capture, cases, startup_ns):
    from stilra_profile.evidence import exit_evidence, identity
    from stilra_profile.services import (
        analyze_services,
        component_records,
        exit_records,
        presented_records,
    )

    evidence = identity() | {
        "start_mono_ns": startup_ns,
        "duration_ns": time.monotonic_ns() - startup_ns,
    }
    traces = {}
    records = []
    live = set()

    for path in capture.directory.glob("*.trace.json"):
        component = path.name.removesuffix(".trace.json")

        if component.rpartition("-")[2].isdigit():
            component = component.rpartition("-")[0]

        document = json.loads(path.read_text())
        live.add((document.get("processId"), document.get("processStartTicks")))

        for record in component_records(document, component):
            records.append(record)
            kind = record["kind"].removeprefix("service:")
            traces.setdefault((component, kind), []).append(record["duration_ns"])

    for _, tail in exit_evidence(capture.env["XDG_RUNTIME_DIR"], evidence, live):
        for record in exit_records(tail):
            records.append(record)
            kind = record["kind"].removeprefix("service:")
            traces.setdefault((tail["source"], kind), []).append(record.get("duration_ns", 0))

    frame_path = capture.directory / "frames.jsonl"

    if frame_path.exists():
        with frame_path.open() as stream:
            records.extend(presented_records(map(json.loads, stream)))

    expected = {"stilra-greeter": ("greeter-auth",)}

    for case in cases:
        for component, kinds in EXPECTED.get(case, {}).items():
            expected[component] = expected.get(component, ()) + kinds

    for component, kinds in expected.items():
        for kind in kinds:
            values = traces.get((component, kind), ())
            assert values and (kind in MILESTONES or max(values) > 0), (
                component,
                kind,
                traces.keys(),
            )

    joins = analyze_services(records)["joins"]
    joined = {row["target"]["kind"] for row in joins}

    for case, targets in (
        ("panel-dashboard", ("service:minute-clock-fire",)),
        ("files-trash", ("service:files-thumbnail",)),
        ("wallpaper", ("service:image-decode",)),
        ("webrtc-share", ("service:portal-frame-ready", "service:pipewire-published")),
        ("screenshot-region", ("service:screenshot-write",)),
    ):
        if case in cases:
            assert set(targets) <= joined, (case, joined)

    if any(row["kind"] == "surface-presented" for row in records):
        assert any(
            row["origin"]["args"].get("component") == "panel"
            and row["target"]["kind"] == "surface-presented"
            for row in joins
        ), joined

        if "osd-power" in cases:
            assert any(
                row["origin"]["kind"] == "service:overlay-show"
                and row["origin"]["args"].get("component") == "osd"
                and row["target"]["kind"] == "surface-presented"
                for row in joins
            ), joined

    print("profile services " + ", ".join(sorted(expected)), flush=True)
