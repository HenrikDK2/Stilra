"""bench-idle `notification`: cost of one timed toast while its countdown bar runs and while
hover pauses it (owner capture 20261209T181539, E5).

A private D-Bus daemon and `stilra-notify` run next to the headless wm (5120x1440@120, scale
1.15, Vulkan). One 20 s toast is shown; window `countdown` samples the daemon's wakes/s, the
wm's composed frames/s and loop turns/s after the entry motion settled, then the pointer moves
onto the toast and window `paused` samples the same once the hover has stopped the countdown.
Plain passes read `/proc` and the wm trace; daemon commits/s need the profiler's
`client-commit` spans, so they come from the one profiled pass and fill the plain rows.
"""

import subprocess as sp
import time

from jeepney import DBusAddress, new_method_call
from jeepney.io.blocking import open_dbus_connection

from flow_session import BIN, session
from private_bus import private_bus
import idle_desktop
import idle_probe
import idle_profile
import idle_scenarios

WINDOWS = ("countdown", "paused")
MODES = ("vulkan",)
METRICS = ("daemon_wakes_s", "daemon_commits_s", "frames_s", "wm_turns_s")
NAME = "org.freedesktop.Notifications"
TARGET = DBusAddress("/org/freedesktop/Notifications", NAME, NAME)
BUS = DBusAddress("/org/freedesktop/DBus", "org.freedesktop.DBus", "org.freedesktop.DBus")
TOAST_MS = 20000
WINDOW_S = 3
# Entry motion, then hover latency, before a window is read.
SETTLE_S = 1.5
# Toast card in physical px of the 5120x1440 output: top-right corner, 1.15 scale.
HOVER = (4930, 70)


def call(address, target, method, signature, values):
    with open_dbus_connection(address) as bus:
        return bus.send_and_get_reply(new_method_call(target, method, signature, values)).body[0]


def notify(address, title, body):
    values = ("Bench", 0, "", title, body, [], {}, TOAST_MS)

    return call(address, TARGET, "Notify", "susssasa{sv}i", values)


def wait_owner(address, timeout=15):
    deadline = time.monotonic() + timeout

    while time.monotonic() < deadline:
        if call(address, BUS, "NameHasOwner", "s", (NAME,)):
            return

        time.sleep(0.1)

    raise TimeoutError(f"nobody owns {NAME}")


def sample(pids):
    """`WINDOW_S` seconds of the daemon and wm: (daemon rates, wm rates, (start, end))."""
    before = {name: idle_probe.counters(pid) for name, pid in pids.items()}
    time.sleep(WINDOW_S)
    after = {name: idle_probe.counters(pid) for name, pid in pids.items()}

    return (
        idle_probe.rates(before["daemon"], after["daemon"]),
        idle_probe.rates(before["wm"], after["wm"]),
        (before["wm"]["at"], after["wm"]["at"]),
    )


def measure(*, directory=None):
    """Both windows of one toast: `<window>_<metric>` keys; with `directory`, profiled."""
    env = {"WM_VK_RENDER_NODE": "0", "STILRA_PROFILE": None, "WM_PROFILE": None}

    if directory is not None:
        directory.mkdir(parents=True, exist_ok=True)
        env.update(WM_PROFILE=str(directory.resolve()), STILRA_PROFILE="1")

    args = idle_desktop.session_args("notification", "sdr")
    samples = {}

    with session(*args, env=env, config=idle_scenarios.CONFIG) as current:
        address = current.env["DBUS_SESSION_BUS_ADDRESS"]

        with private_bus(current.path, address=address, env=current.env):
            daemon = current.process([BIN / "stilra-notify"], env=current.env)
            wait_owner(address)
            notify(address, "Bench toast", "countdown bar")
            time.sleep(SETTLE_S)
            pids = {"daemon": daemon.pid, "wm": current.wm.pid}
            samples["countdown"] = sample(pids)
            pointer = current.process(
                [BIN / "wm-bench", "pointer"],
                env={"WM_BENCH_SIZE": idle_desktop.SIZE},
                stdin=sp.PIPE,
                stdout=sp.DEVNULL,
            )
            pointer.stdin.write(f"move {HOVER[0]} {HOVER[1]}\n".encode())
            pointer.stdin.flush()
            time.sleep(SETTLE_S)
            samples["paused"] = sample(pids)
            error = idle_desktop.finish(current)
            trace = (current.path / "trace").read_text()
            capture = current.capture.directory if current.capture else None

    row = {}

    for name, (daemon_rates, wm_rates, (start, end)) in samples.items():
        row[f"{name}_daemon_wakes_s"] = daemon_rates["wakes_s"]
        row[f"{name}_daemon_cpu"] = daemon_rates["cpu"]
        row[f"{name}_wm_turns_s"] = wm_rates["turns_s"]
        row[f"{name}_wm_cpu"] = wm_rates["cpu"]
        row[f"{name}_frames_s"] = idle_desktop.presents(trace, start, end) / (end - start)

        if capture is not None:
            evidence = idle_profile.evidence(capture, start, end)
            row[f"{name}_daemon_commits_s"] = evidence["commits_s"]
            row[f"{name}_profile"] = dict(evidence, report_error=error)

    return row


def run(mode, runs, window, directory):
    """`runs` plain passes plus one profiled pass whose commits/s fill every plain row."""
    plain = [measure() for _ in range(runs)]
    profiled = measure(directory=directory)

    for row in plain:
        for name in WINDOWS:
            row[f"{name}_daemon_commits_s"] = profiled[f"{name}_daemon_commits_s"]

    return plain, profiled


def mean(rows, key):
    return sum(row[key] for row in rows) / len(rows)


HEADER = (
    "| scenario | window | daemon wakes/s | daemon commits/s | wm frames/s | wm turns/s |\n"
    "|---|---|---:|---:|---:|---:|"
)


def table(label, rows):
    return "\n".join(
        f"| {label} | {name} | "
        + " | ".join(f"{mean(rows, f'{name}_{key}'):.1f}" for key in METRICS)
        + " |"
        for name in WINDOWS
    )


def evidence(label, profiled):
    """Profiled wm wakes by source per window (never gated)."""
    lines = []

    for name in WINDOWS:
        sources = profiled[f"{name}_profile"]["sources"]
        text = ", ".join(f"{source} {rate:.1f}" for source, rate in list(sources.items())[:6])
        lines.append(f"  {label} {name} wm wakes/s by source (profiled): {text}")

    return lines
