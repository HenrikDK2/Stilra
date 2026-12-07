"""Mixed native/X11 input, window lifecycle and metadata workload."""

from bisect import bisect_right
from itertools import pairwise
import json
import os
from pathlib import Path
from shutil import which
import subprocess as sp
import bench_session as bench
from bench_session import TIMEOUT, WARMUP, descendants, receive, session, stats, stop

SAMPLE_NAMES = (
    "native_key",
    "x_key",
    "mixed_focus_frame",
    "map_frame",
    "cold_connect_frame",
    "configure",
    "property_configure_cpu",
)
TRACE_EVENT_NAMES = ("focus", "frame", "map", "x_map_request")
# Extra trace capacity beyond the measured iterations, for map and property events.
TRACE_SLACK_EVENTS = 50
# Property updates the compositor must sustain per second before the wait times out.
PROPERTY_TIMEOUT_DIVISOR = 100


class XWaylandRun:
    """One private session with the clients and counters of a single sample round."""

    def __init__(self, s, iterations, samples):
        self.s = s
        self.iterations = iterations
        self.samples = samples
        (self.authority,) = self.s.path.glob("wm-X*-*.auth")
        self.compositor_pid = self.find_compositor_pid()

    def find_compositor_pid(self):
        """Pid named by the X authority file the compositor created."""
        # Profiling wrappers may be the immediate process; the authority is
        # named for the compositor that created this private Wayland socket.
        pid = int(self.authority.stem.rsplit("-", 1)[1])

        if pid != self.s.wm.pid and pid not in descendants(self.s.wm.pid):
            raise RuntimeError("foreign X authority")

        return pid

    def run_cube(self, frames):
        display = self.authority.stem.split("-")[1].removeprefix("X")
        environment = dict(self.s.env, DISPLAY=f":{display}", XAUTHORITY=str(self.authority))

        if mesa := os.environ.get("WM_APPS_MESA"):
            drivers = Path(mesa) / "share/vulkan/icd.d"
            environment["VK_DRIVER_FILES"] = ":".join(map(str, sorted(drivers.glob("*.json"))))

        client = self.s.process(
            [which("vkcube"), "--wsi", "xcb", "--present_mode", "2", "--c", str(frames)],
            env=environment,
        )

        if client.wait(timeout=TIMEOUT + frames / 20) != 0:
            raise RuntimeError("vkcube XCB failed")

    def x_client(self, work="keys", count=0):
        """Start an X11 client; return (process, connect timestamp)."""
        process = self.s.process(
            [self.s.bench, "xsurface", str(self.compositor_pid), work, str(count)],
            stdin=sp.PIPE,
            stdout=sp.PIPE,
        )
        tag, connected_at = receive(process).split()
        assert tag == "connect"
        receive(process, "enter")

        return process, int(connected_at)

    def measure_keys(self, client, sample_name):
        """Key injection to client receipt, after warm-up."""
        for index in range(self.iterations + WARMUP):
            sent = self.s.send("a")
            _, received = receive(client, "key ", prefix=True).split()

            if index >= WARMUP:
                self.samples[sample_name].append(int(received) - sent)

    def alternate_focus(self, native, anchor, to_native, to_x11):
        """Switch focus between the native and X client; return post-warm-up send times."""
        sends = []

        for index in range(self.iterations + WARMUP):
            native_turn = index % 2 == 0
            sent = self.s.send(to_native if native_turn else to_x11)
            receive(native if native_turn else anchor, "enter")

            if index >= WARMUP:
                sends.append(sent)

        return sends

    def measure_property_cpu(self, properties, windows):
        """Scheduler CPU per property update while several X windows are visible."""
        # Each update is paced by the WM's ConfigureNotify, including the final update.
        for _ in range(windows - 1):
            self.x_client()

        client, _ = self.x_client("properties", properties)
        schedstat = Path(f"/proc/{self.compositor_pid}/schedstat")
        timeout = max(TIMEOUT, properties // PROPERTY_TIMEOUT_DIVISOR)
        start = int(schedstat.read_text().split()[0])
        client.stdin.write(b"start\n")
        done = receive(client, "done ", timeout=timeout, prefix=True)
        end = int(schedstat.read_text().split()[0])
        latencies = json.loads(done.removeprefix("done "))
        assert len(latencies) == properties
        self.samples["property_configure_cpu"].append((end - start) // properties)
        self.samples["configure"].extend(latencies)

    def trace_times(self):
        """Timestamps of the traced events of interest, by event name."""
        lines = [line.split() for line in (self.s.path / "trace").read_text().splitlines()]
        return {
            name: [int(row[0]) for row in lines if len(row) == 3 and row[1] == name]
            for name in TRACE_EVENT_NAMES
        }


def following(times, name, stamp):
    """First `name` event stamp after `stamp`."""
    return times[name][bisect_right(times[name], stamp)]


def record_trace_samples(run, times, sends, cold_connect_ns, maps, windows):
    """Derive map, cold-connect and mixed-focus frame latencies from the trace."""
    requests = times["x_map_request"]

    if len(requests) != 1 + maps + windows:
        raise RuntimeError("missing X MapRequest trace")

    for index, request in enumerate(requests[: maps + 1]):
        frame = following(times, "frame", following(times, "map", request))

        if index == 0:
            run.samples["cold_connect_frame"].append(frame - cold_connect_ns)
        else:
            run.samples["map_frame"].append(frame - request)

    for sent in sends:
        frame = following(times, "frame", following(times, "focus", sent))
        run.samples["mixed_focus_frame"].append(frame - sent)


def xwayland_cadence(count):
    """Measure compositor frame intervals for a FIFO Vulkan XCB client."""
    frames = 2 * (count + WARMUP + 1)

    with session(trace=frames) as s:
        run = XWaylandRun(s, count, {})
        run.run_cube(frames)
        s.finish()
        times = run.trace_times()

    (mapped,) = times["map"]
    start = bisect_right(times["frame"], mapped) + WARMUP
    stamps = times["frame"][start : start + count + 1]

    return {"Xwayland Vulkan XCB frame interval": [end - start for start, end in pairwise(stamps)]}


def xwayland(n, maps, repeats, properties, windows, size, *, raw=False):
    """Client receipt timestamps, compositor trace spans, private wm scheduler CPU."""
    samples = {name: [] for name in SAMPLE_NAMES}
    width, height = map(int, size.split("x"))
    # The second window sits to the right in the default ultrawide layout.
    left, right = "Super+Left", "Super+Right"
    to_native, to_x11 = (right, left) if width >= 3 * height else (left, right)

    for _ in range(repeats):
        with session(trace=n + maps + windows + TRACE_SLACK_EVENTS) as s:
            run = XWaylandRun(s, n, samples)
            anchor, cold_connect_ns = run.x_client()

            for _ in range(maps):
                client, _ = run.x_client()
                stop(client)
                receive(anchor, "enter")

            native = s.process([s.bench, "surface", "keys"], stdout=sp.PIPE)
            receive(native, "enter")
            run.measure_keys(native, "native_key")
            s.send(to_x11)
            receive(anchor, "enter")
            run.measure_keys(anchor, "x_key")
            sends = run.alternate_focus(native, anchor, to_native, to_x11)
            run.measure_property_cpu(properties, windows)
            s.finish()
            times = run.trace_times()
            record_trace_samples(run, times, sends, cold_connect_ns, maps, windows)

    if raw:
        return samples

    return dict(
        iterations=n,
        sessions=repeats,
        warm_maps=maps,
        properties=properties,
        additional_x_windows=windows,
        size=size,
        samples_ns={name: stats(values) for name, values in samples.items()},
    )


def mixed_xwayland(count):
    result = xwayland(count, count, 1, count, 2, bench.SIZE, raw=True)
    return {
        "Xwayland key": result["x_key"],
        "Xwayland focus/frame": result["mixed_focus_frame"],
        "Xwayland map/frame": result["map_frame"],
        "Xwayland cold connect/frame": result["cold_connect_frame"],
        "Xwayland configure": result["configure"],
        "Xwayland property/configure CPU/event": result["property_configure_cpu"],
    }


def xwayland_key_delivery(count):
    """Time one virtual press through Xwayland to its client's KeyPress."""
    with session() as s:
        samples = {"Xwayland key delivery": []}
        run = XWaylandRun(s, count, samples)
        target, _ = run.x_client()
        run.measure_keys(target, "Xwayland key delivery")
        s.finish()

    return samples


def xwayland_motion_delivery(count):
    """Time one virtual move through Xwayland to its client's MotionNotify."""
    from bench_drag import PointerClient

    with session() as s:
        target, _ = XWaylandRun(s, count, {}).x_client("motion")
        pointer = PointerClient(s)
        width, height = map(int, bench.SIZE.split("x"))
        center_x, y = width // 2, height // 2
        pointer.command(f"move {center_x} {y}")
        spans = []

        for index in s.trials(count):
            x = center_x + (8 if index % 2 == 0 else -8)
            sent = pointer.command(f"move {x} {y}")

            while True:
                _, stamp, root_x, root_y = receive(target, "motion ", prefix=True).split()
                received = int(stamp)

                if received >= sent and (int(root_x), int(root_y)) == (x, y):
                    spans.append(received - sent)
                    break

        s.finish()

    return {"Xwayland pointer motion delivery": spans[WARMUP:]}


XWAYLAND_INPUT_WORKLOADS = (mixed_xwayland, xwayland_key_delivery, xwayland_motion_delivery)
