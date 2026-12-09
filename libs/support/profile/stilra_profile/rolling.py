"""Save flight recorder data and run guided live comparisons."""

from contextlib import ExitStack, contextmanager
import fcntl
import json
import os
import shutil
import time

from .phases import PHASES, metrics, table
from .bundle import publish
from .evidence import identity
from .metadata import build_metadata
from .proc import TICKS
from .record import signals
from .report import atomic, jsonl, report

REASONS = {
    "manual": "Profile dump shortcut",
    "severe": "A frame exceeded four refresh periods",
    "repeated": "Three frame misses within one second",
}


def capture(session, cutoff, *, trigger=None, scenario=False, directory=None):
    directory = directory or session.capture_path()
    components = session.components()
    end = time.monotonic_ns()
    pid = session.request(f"rolling {cutoff} {directory}")
    metadata = {
        **identity(),
        "wm_pid": pid,
        "wayland_display": session.display,
        "os_release": os.uname().release,
        "diagnostics": build_metadata({str(pid)}),
        "mode": "rolling",
        "deep_perf": False,
        "missing_component_dumps": session.finish_components(components, directory),
        "duration_ns": end - cutoff,
        "start_mono_ns": cutoff,
        "collector_cpu_percent": 0,
        "clock_ticks": TICKS,
        "trigger": trigger,
        "scenario": scenario,
    }
    (directory / "samples.jsonl").touch()
    (directory / "capture.json").write_text(json.dumps(metadata) + "\n")

    if not scenario:
        report(directory, runtime=session.runtime)

    return directory


def flight_recorder(session, reason, cutoff):
    manual = reason == "manual"
    pending = session.capture_path(".pending-")
    prefix = "" if manual else "auto-"
    directory = pending.with_name(prefix + pending.name.removeprefix(".pending-"))

    try:
        capture(session, cutoff, trigger=REASONS[reason], directory=pending)

        with ExitStack() as stack:
            if not manual:
                root = directory.parent
                lock = stack.enter_context((root / ".auto.lock").open("a"))
                fcntl.flock(lock, fcntl.LOCK_EX)
                previous = sorted(
                    (path for path in root.glob("auto-*") if path.is_dir()),
                    key=lambda path: path.stat().st_mtime_ns,
                    reverse=True,
                )

                for expired in previous[19:]:
                    shutil.rmtree(expired)

            pending.rename(directory)
    except (OSError, ValueError, KeyError) as error:
        shutil.rmtree(pending, ignore_errors=True)

        if manual:
            session.request(f"notice Profile capture failed: {error}")

        raise

    if manual:
        archive = None if os.environ.get("STILRA_PROFILE_NO_ZIP") else publish(directory)
        session.request(f"notice Profile saved to {archive or directory}")


@contextmanager
def recording(session):
    with ExitStack() as stack:
        session.acquire(stack)
        stack.enter_context(signals())

        if session.exchange("active")[1] == "off":
            session.request("start")
            stack.callback(session.request, "stop")

        yield


def prompt(message, seconds, step):
    if step:
        input(f"{message}. Press Enter when done.\n")
    else:
        print(f"{message} for {seconds:g} seconds.", flush=True)
        time.sleep(seconds)


def scenario(session, step, workload=None):
    with recording(session):
        root = session.capture_path()

        for phase, label in enumerate(PHASES, 1):
            folder = root / str(phase)
            folder.mkdir()
            begin = time.monotonic_ns()
            session.request(f"marker {phase}")
            prompt(label, 10, step)
            session.request(f"marker {phase + 1}")
            capture(session, begin, scenario=True, directory=folder)

    (root / "scenario.json").write_text(json.dumps({"phases": PHASES, "workload": workload}) + "\n")
    scenario_report(root, runtime=session.runtime)

    return root


def scenario_report(root, *, runtime=None):
    specification = json.loads((root / "scenario.json").read_text())
    labels = specification if isinstance(specification, list) else specification["phases"]
    rows = []

    for phase, label in enumerate(labels, 1):
        data = report(root / str(phase), runtime=runtime)
        row = next(iter(data["phases"]), {"phase": label, "unavailable": True})
        rows.append({**row, "coverage": data["coverage"]["frames"]})

    lines = ["# Scenario phases", "", *table(rows, "phase", "Phase"), ""]
    atomic(root, "report.md", lambda path: path.write_text("\n".join(lines)))
    atomic(root, "report.json", lambda path: path.write_text(json.dumps({"phases": rows}) + "\n"))


def bisect(session, step):
    variants = {
        "blur": "Blur off",
        "animations": "Animations off",
        "color": "Display correction off",
        "renderer": "Alternate renderer",
        "scale": "Scale 1",
        "cursor-plane": "Cursor plane off",
    }
    rows = []

    with recording(session):
        root = session.capture_path()

        try:
            for setting, label in {"baseline": "Baseline", **variants}.items():
                if setting != "baseline" and session.exchange(f"bisect {setting}")[1]:
                    rows.append({"state": label, "unavailable": True})
                    continue

                try:
                    begin = time.monotonic_ns()
                    prompt(f"{label}. Repeat the same interaction", 5, step)
                    folder = root / setting
                    folder.mkdir()
                    folder = capture(session, begin, directory=folder)
                finally:
                    session.request("restore")

                rows.append({"state": label, **metrics(jsonl(folder / "frames.jsonl"))})
        finally:
            session.request("restore")

    summary = "\n".join(table(rows, "state", "State")) + "\n"
    (root / "report.md").write_text(summary)
    print(summary, end="")

    return root
