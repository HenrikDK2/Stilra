"""Mixed native/X11 input, window lifecycle and metadata workload."""

from bisect import bisect_right
from pathlib import Path
import subprocess as sp
from bench_session import TIMEOUT, WARMUP, descendants, receive, session, stats, stop

SAMPLE_NAMES = (
    "native_key",
    "x_key",
    "mixed_focus_frame",
    "map_frame",
    "cold_connect_frame",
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
        self.compositor_pid = self.find_compositor_pid()

    def find_compositor_pid(self):
        """Pid named by the X authority file the compositor created."""
        # Profiling wrappers may be the immediate process; the authority is
        # named for the compositor that created this private Wayland socket.
        (authority,) = self.s.path.glob("wm-X*-*.auth")
        pid = int(authority.stem.rsplit("-", 1)[1])

        if pid != self.s.wm.pid and pid not in descendants(self.s.wm.pid):
            raise RuntimeError("foreign X authority")

        return pid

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
            tag, received = receive(client).split()
            assert tag == "key"

            if index >= WARMUP:
                self.samples[sample_name].append(int(received) - sent)

    def alternate_focus(self, native, anchor):
        """Switch focus between the native and X client; return post-warm-up send times."""
        sends = []

        for index in range(self.iterations + WARMUP):
            to_native = index % 2 == 0
            sent = self.s.send("Super+Left" if to_native else "Super+Right")
            receive(native if to_native else anchor, "enter")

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
        start = int(schedstat.read_text().split()[0])
        client.stdin.write(b"start\n")
        receive(client, "done", timeout=max(TIMEOUT, properties // PROPERTY_TIMEOUT_DIVISOR))
        end = int(schedstat.read_text().split()[0])
        self.samples["property_configure_cpu"].append((end - start) // properties)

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


def xwayland(n, maps, repeats, properties, windows, size, *, raw=False):
    """Client receipt timestamps, compositor trace spans, private wm scheduler CPU."""
    samples = {name: [] for name in SAMPLE_NAMES}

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
            s.send("Super+Right")
            receive(anchor, "enter")
            run.measure_keys(anchor, "x_key")
            sends = run.alternate_focus(native, anchor)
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
