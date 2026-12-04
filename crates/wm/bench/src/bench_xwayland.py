"""Mixed native/X11 input, window lifecycle and metadata workload."""

from bisect import bisect_right
from pathlib import Path
import subprocess as sp
from bench_session import TIMEOUT, WARMUP, descendants, receive, session, stats, stop


def xwayland(n, maps, repeats, properties, windows, size):
    """Client receipt timestamps, compositor trace spans, private wm scheduler CPU."""
    samples = {
        name: []
        for name in (
            "native_key",
            "x_key",
            "mixed_focus_frame",
            "map_frame",
            "cold_connect_frame",
            "property_configure_cpu",
        )
    }
    for _ in range(repeats):
        with session(trace=n + maps + windows + 50) as s:
            # Profiling wrappers may be the immediate process; the authority is
            # named for the compositor that created this private Wayland socket.
            (auth,) = s.path.glob("wm-X*-*.auth")
            pid = int(auth.stem.rsplit("-", 1)[1])
            if pid != s.wm.pid and pid not in descendants(s.wm.pid):
                raise RuntimeError("foreign X authority")

            def xclient(work="keys", count=0):
                p = s.process(
                    [s.bench, "xsurface", str(pid), work, str(count)], stdin=sp.PIPE, stdout=sp.PIPE
                )
                tag, start = receive(p).split()
                assert tag == "connect"
                receive(p, "enter")
                return p, int(start)

            def keys(p, name):
                for i in range(n + WARMUP):
                    start = s.send("a")
                    tag, end = receive(p).split()
                    assert tag == "key"
                    if i >= WARMUP:
                        samples[name].append(int(end) - start)

            anchor, cold = xclient()
            for _ in range(maps):
                p, _ = xclient()
                stop(p)
                receive(anchor, "enter")
            native = s.process([s.bench, "surface", "keys"], stdout=sp.PIPE)
            receive(native, "enter")
            keys(native, "native_key")
            s.send("Super+Right")
            receive(anchor, "enter")
            keys(anchor, "x_key")
            sends = []
            for i in range(n + WARMUP):
                to_native = i % 2 == 0
                start = s.send("Super+Left" if to_native else "Super+Right")
                receive(native if to_native else anchor, "enter")
                if i >= WARMUP:
                    sends.append(start)
            # Stress metadata with multiple visible X windows. Each update is
            # paced by the WM's ConfigureNotify, including the final update.
            for _ in range(windows - 1):
                xclient()
            p, _ = xclient("properties", properties)
            stat = Path(f"/proc/{pid}/schedstat")
            start = int(stat.read_text().split()[0])
            p.stdin.write(b"start\n")
            receive(p, "done", timeout=max(TIMEOUT, properties // 100))
            end = int(stat.read_text().split()[0])
            samples["property_configure_cpu"].append((end - start) // properties)
            s.finish()
            trace = [line.split() for line in (s.path / "trace").read_text().splitlines()]
            times = {
                name: [int(row[0]) for row in trace if len(row) == 3 and row[1] == name]
                for name in ("focus", "frame", "map", "x_map_request")
            }

            def following(name, stamp):
                return times[name][bisect_right(times[name], stamp)]

            requests = times["x_map_request"]
            if len(requests) != 1 + maps + windows:
                raise RuntimeError("missing X MapRequest trace")
            for i, request in enumerate(requests[: maps + 1]):
                frame = following("frame", following("map", request))
                if i == 0:
                    samples["cold_connect_frame"].append(frame - cold)
                else:
                    samples["map_frame"].append(frame - request)
            for start in sends:
                frame = following("frame", following("focus", start))
                samples["mixed_focus_frame"].append(frame - start)
    return dict(
        iterations=n,
        sessions=repeats,
        warm_maps=maps,
        properties=properties,
        additional_x_windows=windows,
        size=size,
        samples_ns={k: stats(v) for k, v in samples.items()},
    )
