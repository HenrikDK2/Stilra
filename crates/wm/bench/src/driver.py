"""Embedded benchmark CLI and native Wayland workloads."""
import argparse
from bisect import bisect_right
from collections import Counter
import json
import os
from pathlib import Path
import re
import signal
import subprocess as sp
import time
import bench_session
from bench_session import CLOCK, SIZE, TIMEOUT, WARMUP, WORKERS, descendants, receive, session, stats, stop, window
from bench_xwayland import xwayland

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


def drag_latency(iterations, load):
    from bisect import bisect_left

    with session(trace=iterations + WARMUP) as s:
        if load:
            s.workers()
        s.surface()
        pointer = s.process([s.bench, "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
        receive(pointer, "ready")

        def command(line):
            pointer.stdin.write((line + "\n").encode())
            return int(receive(pointer))

        width, height = map(int, SIZE.split("x"))
        x, y = width // 2, height // 2
        command(f"drag left {x} {y}")
        cpu_file = Path(f"/proc/{s.wm.pid}/schedstat")
        intervals = []
        for i in range(iterations + WARMUP):
            if i == WARMUP:
                before = int(cpu_file.read_text().split()[0])
            sent = command(f"move {x + 1 + i % 2} {y}")
            if i >= WARMUP:
                intervals.append((sent, CLOCK()))
        cpu = int(cpu_file.read_text().split()[0]) - before
        command("button left up")
        s.finish()

        frames = []
        for line in (s.path / "trace").read_text().splitlines():
            timestamp, event, _ = line.split()
            if event == "frame":
                frames.append(int(timestamp))
        samples = []
        for sent, completed in intervals:
            index = bisect_left(frames, sent)
            if index < len(frames) and frames[index] <= completed:
                samples.append(frames[index] - sent)
        missing = iterations - len(samples)
        return dict(
            scenario="drag",
            size=SIZE,
            requested=iterations,
            attempted=len(intervals),
            metrics_ns={"send_frame": stats(samples)},
            wm_cpu_ns_per_motion=cpu / iterations,
            failures={"missing_frame": missing} if missing else {},
            malformed_lines=0,
        )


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
        "--scenario", choices=["focus", "launch", "drag"], required=True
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
    SIZE=bench_session.SIZE=args.size
    if not re.fullmatch(r"[1-9]\d*x[1-9]\d*", SIZE) or not all(5<=int(v)<=8192 for v in SIZE.split("x")):parser.error("invalid output size")
    if args.command == "latency":
        if args.iterations < 1:
            parser.error("iterations must be positive")
        if args.scenario == "drag":
            result = drag_latency(args.iterations, args.load)
        else:
            result = latency(args.scenario, args.iterations, args.load)
    elif args.command == "xwayland":
        if min(args.iterations,args.maps,args.sessions,args.properties,args.windows)<1:
            parser.error("Xwayland counts must be positive")
        result = xwayland(args.iterations,args.maps,args.sessions,args.properties,args.windows,SIZE)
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
