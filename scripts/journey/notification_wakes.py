"""Profile one timed toast: while only the countdown runs the daemon has no frame-callback
loop; its deadline timer fires when the bar's next step is due (at most 30 per second) and
each step repaints and commits only the bar rows. Hovering pauses it: no wakes at all."""

import json
import time
from contextlib import closing
from pathlib import Path
from statistics import median

from jeepney import MatchRule
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

import metrics
from frame_pixels import Frame
from notification_cases import NAME, call, notify, signal
from session_io import recorded_frames
from sharing import Bus

DEADLINE_SITE = "libs/protocol/wlclient/src/deadline.rs"
DISARM = next(
    number
    for number, line in enumerate(
        (Path(__file__).resolve().parents[2] / DEADLINE_SITE).read_text().splitlines(), 1
    )
    if "self.timer.set(0)" in line
)
# Settle after close: exit motion, hide and the expiry pass.
SETTLE_S = 1.0
PROFILER_TOAST_S = 5.0
# Top band of the default top-right card at 1.15×, where the bar tip moves 1–2 s in.
BAR_BAND = (1540, 10, 370, 30)
# Watch the bar after the entry motion settled.
SMOOTH_FROM_S, SMOOTH_S = 1.0, 1.0
# Steady bar-only frames between entry and exit motion, for the CPU figure.
STEADY_S = 3.0
MAX_BAR_DAMAGE_PX = 4000
# A 5 s bar of ~340 px moves ~68 px/s; a 1/30 s step is ~2-3 px.
MAX_STEP_PX = 6
MIN_STEPS_PER_S = 20
MAX_STEPS_PER_S = 35
# Daemon wakes and bar commits per second while only the countdown runs; every commit
# also wakes the daemon once for the compositor's buffer release.
MAX_STEADY_WAKES_PER_S = 62
MAX_STEADY_COMMITS_PER_S = 30
# Wakes allowed while hover pauses the countdown (a stray D-Bus wake would still be one).
MAX_HELD_WAKES = 2
HELD_S = 1.5


def notify_wakeups(directory):
    for path in sorted(Path(directory).glob("*.wakeups.json")):
        data = json.loads(path.read_text())

        if "notify" in data["component"]:
            return data

    raise AssertionError(f"no stilra-notify wakeups in {directory}")


def ctxt_switches(pid):
    """Voluntary context switches of every daemon thread: one per wake from poll."""
    return sum(
        int(line.split()[1])
        for path in (Path("/proc") / str(pid) / "task").glob("*/status")
        for line in path.read_text().splitlines()
        if line.startswith("voluntary_ctxt_switches")
    )


def steady_wakes(data, start_ns, end_ns):
    """Daemon wakes of each whole second that lies inside [start_ns, end_ns]."""
    seconds = {}

    for source in data["sources"]:
        for second, count in source["per_second"]:
            if start_ns <= second and second + 1_000_000_000 <= end_ns:
                seconds[second] = seconds.get(second, 0) + count

    return sorted(seconds.values())


def daemon_pid():
    return next(
        int(path.parent.name)
        for path in Path("/proc").glob("[0-9]*/comm")
        if path.read_text(errors="ignore").strip() == "stilra-notify"
    )


def cpu_ns(pid):
    return int((Path("/proc") / str(pid) / "schedstat").read_text().split()[0])


def cpu_ticks(pid):
    fields = (Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def changed_span(before, after):
    """Width of the columns that differ between two same-size frames, 0 if equal."""
    if before.data == after.data:
        return 0

    stride, size = before.stride, before.stride // before.width
    left, right = before.width, -1

    for y in range(before.height):
        a, b = before.row(y), after.row(y)

        if a != b:
            pixels = range(0, stride, size)
            differ = [x // size for x in pixels if a[x : x + size] != b[x : x + size]]
            left, right = min(left, differ[0]), max(right, differ[-1])

    return right - left + 1


def bar_steps(desktop, seconds):
    """Column span of every change between consecutive presented frames in the bar band."""
    spans, previous = [], None
    end = time.monotonic() + seconds

    with closing(recorded_frames(desktop.frames)) as events:
        for raw in events:
            band = Frame.parse(raw).crop(*BAR_BAND)

            if previous is not None and (span := changed_span(previous, band)):
                spans.append(span)

            previous = band

            if time.monotonic() >= end:
                return spans


def commit_damage(directory, surface):
    """Damaged pixels of each wm `commit-copy` of `surface`."""
    trace = json.loads((Path(directory) / "trace.json").read_text())
    events = trace["traceEvents"] if isinstance(trace, dict) else trace
    copies = [event["args"] for event in events if event.get("name") == "commit-copy"]

    return [args["arg2"] for args in copies if args["arg0"] == surface]


def toast_maps(desktop, after):
    """wm log rows of toast surfaces mapped since monotonic `after`."""
    rows = desktop.log.read_bytes().splitlines()

    return [
        row
        for row in rows
        if b'namespace="notifications"' in row
        and b"msg=first map" in row
        and int(row.split(b"mono_ns=")[1].split()[0]) >= after
    ]


def timer(desktop):
    """The first toast after start and one after hide cost the same: paced frames only."""
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        call(bus, message_bus, "AddMatch", "s", (MatchRule(interface=NAME).serialise(),))
        pid = daemon_pid()
        desktop.step("profile the first toast: frame-paced bar, no timer spin")
        hidden = profiled_toast(desktop, bus, pid, "first")
        desktop.step("no toast surface maps while nothing is shown")
        time.sleep(SETTLE_S)
        assert not toast_maps(desktop, hidden), toast_maps(desktop, hidden)
        desktop.step("profile a toast after hide: same cost as the first")
        profiled_toast(desktop, bus, pid, "again")
        desktop.step("hover pauses the countdown: the daemon sleeps")
        time.sleep(PROFILER_TOAST_S + SETTLE_S)
        held = notify(bus, "Held", "timer bar", timeout=5000)
        time.sleep(SMOOTH_FROM_S)
        desktop.pointer("move 1700 60")
        time.sleep(0.5)
        wakes = ctxt_switches(pid)
        time.sleep(HELD_S)
        wakes = ctxt_switches(pid) - wakes
        print(f"hovered toast: {wakes} daemon wakes in {HELD_S} s")
        metrics.record(toast_held_wakes=wakes)
        assert wakes <= MAX_HELD_WAKES, wakes
        desktop.pointer("move 900 500")
        assert signal(bus, "NotificationClosed", held)[1] in (1, 2)
        desktop.step("measure steady bar-frame CPU without the profiler")
        time.sleep(PROFILER_TOAST_S + SETTLE_S)
        identifier = notify(bus, "Unprofiled", "timer bar", timeout=5000)
        time.sleep(SMOOTH_FROM_S)
        before, started = cpu_ns(pid), time.monotonic()
        time.sleep(STEADY_S)
        percent = 100 * (cpu_ns(pid) - before) / ((time.monotonic() - started) * 1e9)
        print(f"unprofiled steady bar frames: {percent:.2f}% core")
        metrics.record(toast_unprofiled_steady_cpu_percent=percent)
        assert signal(bus, "NotificationClosed", identifier) == (identifier, 1)


def profiled_toast(desktop, bus, pid, label):
    """Show a 5 s toast under the profiler; bound timer wakes and arms, check bar steps."""
    directory = desktop.run("stilra-profile", "start", "--no-perf").decode().strip()
    ticks = cpu_ticks(pid)
    started = time.monotonic()
    shown = time.monotonic_ns()
    identifier = notify(bus, f"Profiled {label}", "timer bar", timeout=5000)
    time.sleep(SMOOTH_FROM_S)
    rows = toast_maps(desktop, shown)
    assert len(rows) == 1, (label, rows)
    surface = int(rows[0].split(b" surface=")[1].split()[0])
    steady = cpu_ns(pid), time.monotonic()
    steady_ns = (time.monotonic_ns(), time.monotonic_ns() + int(STEADY_S * 1e9))
    steps = bar_steps(desktop, SMOOTH_S)
    time.sleep(max(0, steady[1] + STEADY_S - time.monotonic()))
    steady_percent = 100 * (cpu_ns(pid) - steady[0]) / ((time.monotonic() - steady[1]) * 1e9)
    assert signal(bus, "NotificationClosed", identifier) == (identifier, 1)
    lifetime = time.monotonic() - started
    time.sleep(SETTLE_S)
    desktop.run("stilra-profile", "stop")
    cpu_ms = (cpu_ticks(pid) - ticks) * 10
    # The profiler announces its zip with its own `notify-send -t 5000` toast; its close
    # signal goes only to notify-send, so wait out its timeout and hide.
    time.sleep(PROFILER_TOAST_S + SETTLE_S)
    settled = time.monotonic_ns()
    damage = commit_damage(directory, surface)
    data = notify_wakeups(directory)
    sources = {source["name"]: source for source in data["sources"]}
    timer = sources.get("deadline timer", {"total": 0})["total"]
    wayland = sources.get("wayland connection", {"total": 0})["total"]
    # Disarming (`set(0)`) is recorded as a zero-delay arm at its own line; skip it.
    arms = [row for row in data["timers"] if row["file"] == DEADLINE_SITE and row["line"] != DISARM]
    armed = sum(row["arms"] for row in arms)
    soonest = min((row["min_delay_ns"] for row in arms), default=None)
    window = lifetime + SETTLE_S
    print(
        f"{label}: lifetime {lifetime:.2f} s, timer wakes {timer} ({timer / window:.1f}/s), "
        f"wayland wakes {wayland} ({wayland / window:.1f}/s), arms {armed} "
        f"(min {soonest} ns), cpu {cpu_ms} ms, bar steps {len(steps)}/{SMOOTH_S:.0f} s "
        f"max {max(steps, default=0)} px, cpu {cpu_ms / window / 10:.2f}% core "
        f"(steady bar frames {steady_percent:.2f}%), commits {len(damage)} damage median "
        f"{median(damage) if damage else None} px max {max(damage, default=None)} px"
    )
    metrics.record(
        **{
            f"toast_{label}_timer_wakes": timer,
            f"toast_{label}_wayland_wakes": wayland,
            f"toast_{label}_arms": armed,
            f"toast_{label}_cpu_ms": cpu_ms,
            f"toast_{label}_steady_cpu_percent": steady_percent,
            f"toast_{label}_bar_steps": len(steps),
            f"toast_{label}_damage_median_px": median(damage) if damage else 0,
        }
    )
    # Bar frames damage only the bar (~1.7k px at 1.15×), not the card (~53k px).
    assert damage and median(damage) <= MAX_BAR_DAMAGE_PX, (label, damage)
    quiet = steady_wakes(data, *steady_ns)
    commits = len(damage) / lifetime
    print(f"{label}: steady wakes/s {quiet}, commits {commits:.1f}/s")
    metrics.record(
        **{
            f"toast_{label}_steady_wakes_per_s": max(quiet, default=0),
            f"toast_{label}_commits_per_s": commits,
        }
    )
    assert quiet and max(quiet) <= MAX_STEADY_WAKES_PER_S, (label, quiet)
    assert commits <= MAX_STEADY_COMMITS_PER_S, (label, len(damage), lifetime)
    # Every arm is a new future deadline, at most one per bar step.
    assert armed <= MAX_STEADY_WAKES_PER_S * window, (label, arms)
    assert soonest is None or soonest > 0, (label, arms)
    assert MIN_STEPS_PER_S * SMOOTH_S <= len(steps) <= MAX_STEPS_PER_S * SMOOTH_S, (label, steps)
    assert max(steps) <= MAX_STEP_PX, (label, steps)

    return settled
