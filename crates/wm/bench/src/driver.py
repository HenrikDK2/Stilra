"""Embedded in wm-bench. Python stdlib controls private processes and samples procfs."""

import argparse
from bisect import bisect_right
from collections import Counter
from contextlib import contextmanager, ExitStack
import json
import os
import re
from pathlib import Path
import select
import signal
import socket
import subprocess as sp
import tempfile
import time

CLOCK = time.monotonic_ns
SIZE = os.environ.get("WM_BENCH_SIZE", "800x600")
WORKERS = 2
TIMEOUT = 4
WARMUP = 4


def stats(values):
    v = sorted(values)

    def rank(p):
        return v[(len(v) * p + 99) // 100 - 1] if v else None

    return dict(
        n=len(v),
        min=v[0] if v else None,
        p50=rank(50),
        p95=rank(95),
        p99=rank(99),
        max=v[-1] if v else None,
    )


def analyze(trace, trials, scenario):
    """Match within disjoint [send, cutoff) windows, preserving file order."""
    starts = [t[0] for t in trials]
    buckets = [[] for _ in trials]
    malformed = 0
    for line in trace.splitlines():
        try:
            stamp, event, arg = line.split()
            stamp = int(stamp)
        except ValueError:
            malformed += 1
            continue
        i = bisect_right(starts, stamp) - 1
        if i >= 0 and stamp < trials[i][1]:
            buckets[i].append((stamp, event, arg))
    focus = scenario == "focus"
    metrics = {
        k: []
        for k in (
            ["dispatch", "send_frame", "key_frame"]
            if focus
            else ["dispatch", "send_frame", "key_spawn", "spawn_map", "map_frame"]
        )
    }
    failures = Counter()
    for (send, _, key, timeout), events in zip(trials, buckets):
        if timeout:
            failures["timeout"] += 1
            continue
        if any(a[0] > b[0] for a, b in zip(events, events[1:])):
            failures["out_of_order"] += 1
            continue

        def find(name, after=-1, arg=None):
            for i in range(after + 1, len(events)):
                _, e, a = events[i]
                if e == name and (arg is None or a == arg):
                    return i
            raise ValueError(name)

        try:
            k = find("key_in", arg=f"{key}:1")
            a = find("action", k, "focus" if focus else "terminal")
            if focus:
                effect = find("focus", k)
            else:
                spawn = find("spawn", k)
                effect = find("map", spawn)
            frame = find("frame", effect)
        except ValueError as exc:
            failures["missing_or_misordered_" + str(exc)] += 1
            continue
        ns = lambda i: events[i][0]
        metrics["dispatch"].append(ns(a) - ns(k))
        metrics["send_frame"].append(ns(frame) - send)
        if focus:
            metrics["key_frame"].append(ns(frame) - ns(k))
        else:
            metrics["key_spawn"].append(ns(spawn) - ns(k))
            metrics["spawn_map"].append(ns(effect) - ns(spawn))
            metrics["map_frame"].append(ns(frame) - ns(effect))
    return dict(
        metrics_ns={k: stats(v) for k, v in metrics.items()},
        failures=dict(failures),
        malformed_lines=malformed,
        attempted=len(trials),
    )


def stop(proc):
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()


def receive(proc, expected=None, timeout=TIMEOUT):
    deadline = time.monotonic() + timeout
    while True:
        if not select.select(
            [proc.stdout], [], [], max(0, deadline - time.monotonic())
        )[0]:
            raise TimeoutError(
                f"waiting for {expected or 'send timestamp'} from {proc.args}"
            )
        line = proc.stdout.readline()
        if not line:
            raise RuntimeError(f"{proc.args} closed output")
        value = line.decode().strip()
        if expected is None or value == expected:
            return value


class Session:
    def __init__(self, path, stack, trace):
        self.path, self.stack = path, stack
        self.bench = Path(os.environ["WM_BENCH_EXE"])
        self.env = os.environ.copy()
        for k in (
            "WAYLAND_SOCKET",
            "DISPLAY",
            "SWAYSOCK",
            "TERM",
            "WM_TERMINAL",
            "WAYLAND_DEBUG",
        ):
            self.env.pop(k, None)
        self.env.update(
            WM_BENCH_SIZE=SIZE,XDG_RUNTIME_DIR=str(path), WAYLAND_DISPLAY="wm-bench", SHELL="/bin/sh"
        )
        for name in (
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ):
            self.env[name] = str(path / name)
        # No shell profiles, blinking prompt, or long-lived terminal grandchildren.
        terminal = path / "terminal"
        terminal.write_text("#!/bin/sh\nexec foot -o cursor.blink=no cat\n")
        terminal.chmod(0o700)
        self.log = stack.enter_context((path / "log").open("w+"))
        args = [
            self.bench.with_name("wm"),
            "--backend",
            "headless",
            "--socket",
            "wm-bench",
            "--size",
            SIZE,
            "--terminal",
            terminal,
        ]
        if config := self.env.get("WM_BENCH_CONFIG"):
            args += ["--config", config]
        if trace:
            args += ["--trace", path / "trace","--trace-events",str(max(1<<18,trace*64))]
        start = CLOCK()
        self.wm = self.process(args, stdout=sp.PIPE)
        receive(self.wm, "wm-bench")
        with socket.socket(socket.AF_UNIX) as probe:
            probe.settimeout(TIMEOUT)
            probe.connect(str(path / "wm-bench"))
        self.startup_ns = CLOCK() - start
        self.keyboard = self.process(
            [self.bench, "stream"], stdin=sp.PIPE, stdout=sp.PIPE
        )
        receive(self.keyboard, "ready")

    def process(self, args, **kw):
        kw.setdefault("stdout", self.log)
        kw.setdefault("stderr", self.log)
        p = sp.Popen(args, env=self.env, start_new_session=True, bufsize=0, **kw)
        self.stack.callback(stop, p)
        return p

    def send(self, key):
        self.keyboard.stdin.write((key + "\n").encode())
        return int(receive(self.keyboard))

    def surface(self, animate=False, progress=False):
        p = self.process(
            [
                self.bench,
                "surface",
                "gated" if progress else ("animate" if animate else "still"),
            ],
            stdout=sp.PIPE,
            stdin=sp.PIPE if progress else sp.DEVNULL,
        )
        receive(p, "enter")
        return p

    def workers(self):
        return [self.process([self.bench, "busy"]) for _ in range(WORKERS)]

    def finish(self):
        self.send("Super+Shift+E")
        if self.wm.wait(timeout=TIMEOUT):
            raise RuntimeError("wm exited unsuccessfully")


@contextmanager
def session(trace=False):
    with (
        tempfile.TemporaryDirectory(prefix="wm-bench-") as directory,
        ExitStack() as stack,
    ):
        try:
            yield Session(Path(directory), stack, trace)
        except Exception as exc:
            log = Path(directory) / "log"
            if log.exists():
                exc.add_note(log.read_text(errors="replace")[-2000:])
            raise


def latency(scenario, n, load):
    with session(trace=n+WARMUP) as s:
        if load:
            s.workers()
        anchor = s.surface(load)
        other = s.surface() if scenario == "focus" else None
        if other:
            receive(anchor, "leave")
        trials = []
        for i in range(n + WARMUP):
            if other:
                right = i % 2 == 0
                combo, key = ("Super+Right", 106) if right else ("Super+Left", 105)
                target, event = (anchor if right else other), "enter"
            else:
                combo, key, target, event = "Super+Return", 28, anchor, "leave"
            sent = s.send(combo)
            try:
                receive(target, event)
                timed_out = False
            except TimeoutError:
                timed_out = True
            end = CLOCK()
            if i >= WARMUP:
                trials.append((sent, end, key, timed_out))
            if timed_out:
                if i < WARMUP:
                    raise RuntimeError("warm-up timed out: " + combo)
                break  # lost synchronization; do not borrow the next effect
            if not other:
                s.send("Super+D")
                receive(anchor, "enter")
        s.finish()
        result = analyze((s.path / "trace").read_text(), trials, scenario)
        return dict(
            scenario=scenario,
            requested=n,
            load=load,
            workers=WORKERS if load else 0,
            animated_surfaces=int(load),
            pacing="keyboard focus events",
            warmup=WARMUP,
            **result,
        )


def fields(path):
    return {
        k: int(v.split()[0])
        for k, v in (
            line.split(":", 1) for line in path.read_text().splitlines() if ":" in line
        )
        if v.strip() and v.split()[0].isdigit()
    }


def sample(pid):
    proc = Path("/proc") / str(pid)
    stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = fields(proc / "smaps_rollup")
    try:
        io = fields(proc / "io")
    except OSError:
        io = {}
    switches = [fields(t / "status") for t in (proc / "task").iterdir()]
    return dict(
        cpu_ticks=int(stat[11]) + int(stat[12]),
        rss_kib=memory["Rss"],
        pss_kib=memory["Pss"],
        voluntary=sum(s["voluntary_ctxt_switches"] for s in switches),
        involuntary=sum(s["nonvoluntary_ctxt_switches"] for s in switches),
        read_bytes=io.get("read_bytes"),
        write_bytes=io.get("write_bytes"),
    )


def descendants(pid):
    for task in (Path("/proc") / str(pid) / "task").iterdir():
        for child in map(int, (task / "children").read_text().split()):
            yield child
            yield from descendants(child)


def snapshot(groups):
    values = {}
    for name, pids in groups.items():
        rows = [sample(p) for p in pids]
        values[name] = {
            k: sum(r[k] for r in rows) if all(r[k] is not None for r in rows) else None
            for k in rows[0]
        }
    return values


def window(groups, wait):
    before = snapshot(groups)
    start = CLOCK()
    wait()
    after = snapshot(groups)
    for name, row in after.items():
        for k in row:
            if k not in ("rss_kib", "pss_kib"):
                row[k] = (
                    row[k] - before[name][k]
                    if None not in (row[k], before[name][k])
                    else None
                )
    return dict(elapsed_ns=CLOCK() - start, groups=after)


def resources():
    starts = []
    for _ in range(20):
        with session() as s:
            starts.append(s.startup_ns)
            s.finish()
    with session() as s:
        # No anchor or resize: wait for foot to receive its first presentation callback.
        client = s.process(
            ["env", "WAYLAND_DEBUG=client", "foot", "-o", "cursor.blink=no", "cat"],
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
        )
        callback = None
        while True:
            msg = receive(client)
            requested = re.search(r"\.frame\(new id wl_callback[#@](\d+)", msg)
            if requested and callback is None:
                callback = requested[1]
            if callback and re.search(rf"wl_callback[#@]{callback}\.done", msg):
                break
        foot = client.pid
        groups = {
            "wm": [s.wm.pid],
            f"foot+child ({foot})": [foot, *descendants(foot)],
            "bench clients": [s.keyboard.pid, os.getpid()],
        }
        idle = window(groups, lambda: time.sleep(30))
        workers = s.workers()
        load = s.surface(True, progress=True)
        groups["bench clients"] += [p.pid for p in [load, *workers]]

        def animate():
            load.stdin.write(b"start\n")
            receive(load, "512 frames", timeout=12)

        active = window(groups, animate)
        s.finish()
        return dict(
            startup_ns=stats(starts),
            first_start_ns=starts[0],
            idle=idle,
            active=active,
            clock_ticks_per_second=os.sysconf("SC_CLK_TCK"),
            workers=WORKERS,
            animated_surfaces=1,
            artifact_bytes={
                name: s.bench.with_name(name).stat().st_size
                for name in ("wm", "wm-bench")
            },
        )


def xwayland(n, maps, repeats, properties, windows):
    """Client receipt timestamps, compositor trace spans, private wm scheduler CPU."""
    samples = {name: [] for name in (
        "native_key", "x_key", "mixed_focus_frame", "map_frame",
        "cold_connect_frame", "property_configure_cpu",
    )}
    for _ in range(repeats):
        with session(trace=n + maps + windows + 50) as s:
            # Profiling wrappers may be the immediate process; the authority is
            # named for the compositor that created this private Wayland socket.
            auth, = s.path.glob("wm-X*-*.auth")
            pid = int(auth.stem.rsplit("-", 1)[1])
            if pid != s.wm.pid and pid not in descendants(s.wm.pid):
                raise RuntimeError("foreign X authority")
            def xclient(work="keys", count=0):
                p = s.process([s.bench, "xsurface", str(pid), work, str(count)],
                              stdin=sp.PIPE, stdout=sp.PIPE)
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
            times = {name: [int(row[0]) for row in trace if len(row) == 3 and row[1] == name]
                     for name in ("focus", "frame", "map", "x_map_request")}
            def following(name, stamp):
                return times[name][bisect_right(times[name], stamp)]
            requests = times["x_map_request"]
            if len(requests) != 1 + maps + windows:
                raise RuntimeError("missing X MapRequest trace")
            for i, request in enumerate(requests[:maps + 1]):
                frame = following("frame", following("map", request))
                if i == 0:
                    samples["cold_connect_frame"].append(frame - cold)
                else:
                    samples["map_frame"].append(frame - request)
            for start in sends:
                frame = following("frame", following("focus", start))
                samples["mixed_focus_frame"].append(frame - start)
    return dict(iterations=n, sessions=repeats, warm_maps=maps, properties=properties,
                additional_x_windows=windows, size=SIZE, samples_ns={k: stats(v) for k,v in samples.items()})


def table(result):
    if "metrics_ns" in result:
        print("nearest-rank, nanoseconds")
        print(
            f"{'metric':<15}"
            + "".join(f"{k:>12}" for k in ("n", "min", "p50", "p95", "p99", "max"))
        )
        for k, v in result["metrics_ns"].items():
            print(f"{k:<15}" + "".join(f"{str(x):>12}" for x in v.values()))
        print(
            "requested",
            result["requested"],
            "attempted",
            result["attempted"],
            "failures",
            result["failures"],
            "malformed trace lines",
            result["malformed_lines"],
        )
    else:
        print(json.dumps(result, indent=2))


def main():
    global SIZE
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    latency_parser = sub.add_parser("latency")
    latency_parser.add_argument(
        "--scenario", choices=["focus", "launch"], required=True
    )
    latency_parser.add_argument("--iterations", type=int, required=True)
    latency_parser.add_argument("--load", action="store_true")
    xp = sub.add_parser("xwayland")
    xp.add_argument("--iterations", type=int, default=1000)
    xp.add_argument("--maps", type=int, default=16)
    xp.add_argument("--sessions", type=int, default=3)
    xp.add_argument("--properties", type=int, default=5000)
    xp.add_argument("--windows", type=int, default=8)
    for p in (sub.add_parser("resources"), latency_parser, xp):
        p.add_argument("--output", type=Path)
        p.add_argument("--size",default=SIZE)
    args = parser.parse_args()
    SIZE=args.size
    if not re.fullmatch(r"[1-9]\d*x[1-9]\d*", SIZE) or not all(5<=int(v)<=8192 for v in SIZE.split("x")):parser.error("invalid output size")
    if args.command == "latency":
        if args.iterations < 1:
            parser.error("iterations must be positive")
        result = latency(args.scenario, args.iterations, args.load)
    elif args.command == "xwayland":
        if min(args.iterations,args.maps,args.sessions,args.properties,args.windows)<1:
            parser.error("Xwayland counts must be positive")
        result = xwayland(args.iterations,args.maps,args.sessions,args.properties,args.windows)
    else:
        result = resources()
    (args.output or Path(args.command + ".json")).write_text(
        json.dumps(result, indent=2) + "\n"
    )
    table(result)
    if result.get("failures") or result.get("malformed_lines"):
        raise SystemExit(1)


if __name__ == "__main__":

    def terminate(signum, frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, terminate)
    main()
