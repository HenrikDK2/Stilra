"""Offline diagnostic for a single-output mixed or Firefox capture. No admission decisions."""
import argparse
from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict
from decimal import Decimal
from itertools import accumulate
import json
from pathlib import Path

MS = 1_000_000
COMPLETE = 1 << 60
CLIENTS = 2
TOP = {"event-handler", "wayland-flush", "commit-schedule", "prepare-draw", "compose"}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def trace_events(path):
    """Stream the compact WM export without retaining client events or samples."""
    prefix = '{"traceEvents":['
    decoder = json.JSONDecoder(parse_float=Decimal)
    with path.open() as stream:
        require(stream.read(len(prefix)) == prefix, "unknown trace format")
        data = stream.read(65536)
        pos = 0
        while True:
            if len(data) - pos < 4096:
                data = data[pos:] + stream.read(65536)
                pos = 0
            require(pos < len(data), "truncated trace")
            if data[pos] == "]":
                meta = json.loads(prefix + data[pos:] + stream.read())
                require(meta["profile"]["clock_domain"] == "linux-clock-monotonic", "clock")
                require(not (meta["droppedEvents"] or meta["overwrittenEvents"]
                             or meta["profile"]["lane_exhausted"]), "trace loss")
                return
            if data[pos] == ",":
                pos += 1
            while True:
                try:
                    row, pos = decoder.raw_decode(data, pos)
                    break
                except json.JSONDecodeError:
                    extra = stream.read(65536)
                    require(extra and len(data) - pos < 1048576, "invalid trace row")
                    data, pos = data[pos:] + extra, 0
            if row["tid"] == 1:
                yield row


def windows(folder):
    report = folder / "stress.md"
    if not report.exists():
        report = folder.parent.parent / "firefox-focus.md"
    if not report.exists():
        raise ValueError("need stress.md or enclosing firefox-focus.md")
    reading = False
    for line in report.read_text().splitlines():
        if line.startswith("| phase | start mono ns |"):
            reading = True
        elif reading and not line.startswith("|"):
            break
        elif reading and not line.startswith("|---"):
            cols = line.split("|")
            yield cols[1].strip(), int(cols[2]), int(cols[3])


def index(intervals):
    pairs = sorted(intervals)
    starts = [a for a, _ in pairs]
    ends = list(accumulate((b for _, b in pairs), max))

    def intersects(a, b):
        i = bisect_left(starts, b)
        return bool(i and ends[i - 1] > a)

    return intersects


def load(folder):
    frames, outputs, periods = {}, set(), set()
    with (folder / "frames.jsonl").open() as stream:
        for line in stream:
            f = json.loads(line)
            outputs.add(f["output"])
            periods.add(f["refresh_ns"])
            require(f["gpu_done_source"] == "calibrated-timestamp", "uncalibrated GPU")
            end, duration = f["gpu_done_ns"], f["stages_ns"]["gpu"]
            require(end and duration and f["frame"] not in frames, "incomplete frame")
            frames[f["frame"]] = (end - duration, end, f["miss_reason"], f["frame_ns"])
    require(len(outputs) == len(periods) == 1, "need one output and one refresh period")
    period = periods.pop()
    require(period > 0, "invalid refresh")
    top, handlers, dispatch, submits, clips = [], [], [], [], defaultdict(list)
    compose = None
    for e in trace_events(folder / "wm.trace.json"):
        name = e["name"]
        if name not in TOP | {"pointer-dispatch", "key-dispatch", "submit", "scene-cover"}:
            continue
        t = int(e["ts"] * 1000)
        end = t + int(e.get("dur", 0) * 1000)
        args = e.get("args", {})
        if name in TOP:
            require(not top or top[-1][1] <= t, "overlapping top-level spans")
            top.append((t, end, str(args["arg0"]) if name == "event-handler" else name))
            if name == "event-handler":
                handlers.append((t, end, args["arg0"]))
            elif name == "compose":
                compose = t, end
        elif name == "scene-cover":
            clips[args["arg3"]].append(args["arg0"])
        elif name == "submit":
            require(compose and compose[0] <= t <= end <= compose[1], "unmatched submit")
            submits.append((t, end, args["arg0"], *compose))
        elif args["arg0"] and args["arg1" if name == "pointer-dispatch" else "arg2"]:
            a = args["arg0"] * MS
            require(a <= t < a + (1 << 32) * MS, "wrapped timestamp")
            dispatch.append((name, a, t))
    require(frames.keys() <= {s[2] for s in submits}, "incomplete submit evidence")
    return period, frames, top, handlers, dispatch, submits, clips


def analyze(folder, width, height):
    period, frames, top, handlers, inputs, submits, clips = load(folder)
    tt = [x[0] for x in top]
    th = [x[0] for x in handlers]
    ts = [x[0] for x in submits]
    completed = [(c, k) for _, _, k, c, _ in submits if k in frames]
    tc = [x[0] for x in completed]
    any_submit = index((a, b) for a, b, *_ in submits)
    long_submit = index((a, b) for a, b, *_ in submits if b - a > period)
    long_gpu = index((a, b) for a, b, *_ in frames.values() if b - a > period)
    result = {"period_ns": period, "frames": len(frames),
              "unmatched_submits": [s[2] for s in submits if s[2] not in frames],
              "interpretation": "headless exposure only, socket readiness and visibility unknown"}
    for phase, lo, hi in windows(folder):
        kind = "key-dispatch" if phase in ("focus A/B", "workspace", "animations") else "pointer-dispatch"
        rows = [(a, t) for n, a, t in inputs if n == kind and lo <= t < hi]
        if not rows:
            continue
        items = {"dispatches": len(rows)}
        result[phase] = items
        exposure = {}
        paired = action_keys(inputs, rows, lo, hi) if phase == "actions" else {}
        ready = {}
        for label in ("all", "no_long_submit_or_gpu", "no_submit", "no_submit_or_long_gpu"):
            stats = Counter(n=0, late_handler=0, miss_late=0, miss_other=0, delay_lower_ns=0)
            totals, following = Counter(), set()
            for a, t in rows:
                b = a + MS
                if label == "no_long_submit_or_gpu" and (long_gpu(a, t) or long_submit(a, t)):
                    continue
                if label.startswith("no_submit") and any_submit(a, t):
                    continue
                if label == "no_submit_or_long_gpu" and long_gpu(a, t):
                    continue
                j = bisect_right(th, t) - 1
                require(j >= 0 and handlers[j][1] >= t, "unmatched dispatch")
                late = handlers[j][0] >= b
                stats["n"] += 1
                stats["late_handler"] += late
                i = bisect_left(tc, t)
                if i < len(completed):
                    k = completed[i][1]
                    following.add(k)
                    stats["miss_late" if late else "miss_other"] += bool(frames[k][2])
                else:
                    stats["missing_next_frame"] += 1
                stats["delay_lower_ns"] += max(0, t - b)
                for u, v, name in top[max(0, bisect_right(tt, b) - 1):bisect_left(tt, t)]:
                    totals[name] += max(0, min(v, t) - max(u, b))
                if label != "all":
                    continue
                for _, v, k, c, d in submits[bisect_right(ts, b):bisect_left(ts, t)]:
                    h = bisect_right(th, c) - 1
                    if h < 0 or h + 1 != j or handlers[j][2] != CLIENTS or v > t:
                        continue
                    u, end, token = handlers[h]
                    if token == COMPLETE and end > b and k in frames:
                        exposure[k] = (end - b, end - u, d - c)
                        if t in paired and handlers[j][0] <= paired[t][0] <= t:
                            ready[k] = {"compose_ns": d - c, "headroom_ns": end - b,
                                        "key_flush_lead_min_ns": end - b + paired[t][1]}
            totals["untracked"] = stats["delay_lower_ns"] - sum(totals.values())
            items[label] = dict(stats, unique_next_frames=len(following), overlap_ns=totals)
        if exposure:
            items["lookahead"] = readiness(exposure, period, clips, frames, width, height, lo, hi)
            if paired:
                items["key_flushed_before_pointer"] = ready
    return result


def action_keys(inputs, pointers, lo, hi):
    """Default workload has twelve keys per block of forty-four pointer probes."""
    offsets = {0: 80, 25: 45, 27: 45, 29: 45, 31: 45, 33: 80, 34: 100,
               35: 100, 36: 100, 37: 100, 38: 90, 41: 90}
    keys = [(a, t) for n, a, t in inputs if n == "key-dispatch" and lo <= t < hi]
    if len(pointers) != 440 or len(keys) != 120:
        return {}
    result = {}
    for i, (send, dispatch) in enumerate(keys):
        offset, delay = list(offsets.items())[i % len(offsets)]
        index = 44 * (i // 12) + offset
        a, t = pointers[index]
        if a < send + delay * MS or (index and pointers[index - 1][1] > send + MS):
            return {}
        result[t] = (dispatch, delay * MS)
    return result


def readiness(exposure, period, clips, frames, width, height, lo, hi):
    data = {"frames": sorted(exposure)}
    for label, delays in (("send_headroom", [0, MS, 4*MS, period, 2*period, 50*MS, 100*MS]),
                          ("handler_duration", [0, MS, 4*MS, period, 2*period])):
        data[label] = {}
        for minimum in delays:
            durations = [c for a, b, c in exposure.values()
                         if (a if label == "send_headroom" else b) > minimum]
            data[label][minimum] = {"frames": len(durations), "compose_ns": sum(durations)}
    subset = {}
    canvas = width * height
    for k in exposure:
        areas = clips[k]
        if not lo <= frames[k][3] < hi or sum(areas) <= canvas or canvas - areas[-1] > 131072:
            continue

        def shapes(area):
            return [(area // h, h) for h in range(1, height + 1)
                    if area > 0 and area % h == 0 and area // h <= width]

        final = shapes(areas[-1])
        if not final or any(h != height for _, h in final):
            continue
        w = final[0][0]
        bounds = []
        for area in areas[:-1]:
            options = shapes(area)
            if options and all(x <= w for x, _ in options):
                bounds.append(min(y * max(0, x + w - width) for x, y in options))
        subset[k] = {"miss": frames[k][2], "prior_clips": len(areas)-1,
                     "single_piece": len(bounds), "positive": sum(bool(x) for x in bounds),
                     "pixels": sum(bounds)}
    data["last_clip"] = subset
    data["last_clip_pixels"] = sum(x["pixels"] for x in subset.values())
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("width", type=int)
    parser.add_argument("height", type=int)
    args = parser.parse_args()
    print(json.dumps(analyze(args.folder, args.width, args.height), indent=2))
