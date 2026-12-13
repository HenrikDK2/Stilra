"""Conservative lower bounds for removing earlier scene scissor overlap.

Run python3 scene_trim.py CAPTURE [--phases FILE]. Requires one axis-aligned
canvas and the compact WM profile trace. No time, VRAM or pixel parity claims.
"""
import argparse
from collections import Counter, defaultdict
from functools import lru_cache
import json
from pathlib import Path
import re
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def trace_events(path):
    """Stream traceEvents and verify the footer without retaining whole traces."""
    decoder = json.JSONDecoder()
    with path.open() as stream:
        prefix = '{"traceEvents":['
        require(stream.read(len(prefix)) == prefix, "unsupported WM trace header")
        data = ""
        pos = 0
        while True:
            if len(data) - pos < 4096:
                data = data[pos:] + stream.read(65536)
                pos = 0
            if data.startswith("]", pos):
                footer = json.loads(prefix + data[pos:] + stream.read())
                require(footer["droppedEvents"] == footer["overwrittenEvents"] == 0,
                        "incomplete trace")
                require(not footer["profile"]["lane_exhausted"], "missing trace lanes")
                break
            if data.startswith(",", pos):
                pos += 1
            try:
                event, pos = decoder.raw_decode(data, pos)
            except json.JSONDecodeError:
                more = stream.read(65536)
                require(more and len(data) - pos < 1048576, "unsupported trace event")
                data, pos = data[pos:] + more, 0
                continue
            if event["name"] in ("scene-cover", "frame-paint-area", "compose-damage"):
                yield event


def analyze(folder, phases_file):
    session = json.loads((folder / "session.json").read_text())
    require(len(session["outputs"]) == 1, "unsupported geometry: need one output")
    out = session["outputs"][0]
    w, h = out["width"], out["height"]
    require(all(type(i) is int and 0 < i <= 65536 for i in (w, h))
            and out.get("transform", 0) in (0, "normal")
            and out.get("x", 0) == out.get("y", 0) == 0,
            "unsupported geometry: need positive, unrotated output at origin")
    canvas = w * h
    if phases_file is None:
        options = [folder / "stress.md", folder.parent.parent / "firefox-focus.md"]
        phases_file = next((p for p in options if p.is_file()), None)
    phases = []
    if phases_file:
        for line in phases_file.read_text().splitlines():
            match = re.match(r"^\| ([^|]+) \| (\d{7,}) \| (\d{7,}) \|", line)
            if match:
                name, start, end = match.groups()
                phases.append((name, int(start), int(end)))
        require(phases, "no monotonic phase intervals")

    frames = {}
    counts = defaultdict(Counter)
    with (folder / "frames.jsonl").open() as source:
        for line in source:
            frame = json.loads(line)
            seq, ts = frame["frame"], frame["frame_ns"]
            require(frame["output"] == out["name"] and seq not in frames,
                    "inconsistent output or duplicate frame")
            names = [name for name, lo, hi in phases if lo <= ts < hi]
            require(len(names) <= 1, "ambiguous phase")
            frames[seq] = names[0] if names else "other"
    require(frames and (not phases or set(frames.values()) != {"other"}),
            "empty frames or unrelated phase file")
    clips = defaultdict(list)
    damage = {}
    for event in trace_events(folder / "wm.trace.json"):
        a = event["args"]
        if event["name"] == "compose-damage":
            require(a["arg2"] == canvas, "unsupported geometry: canvas changed")
        elif event["name"] == "scene-cover":
            area = a["arg0"]
            require(0 < area <= canvas and area == a["arg1"] + a["arg2"],
                    "scene clip incompatible with output geometry")
            clips[a["arg3"]].append((event["ts"], area))
        else:
            require(a["arg0"] not in damage, "duplicate frame-paint-area")
            damage[a["arg0"]] = a["arg2"]

    @lru_cache(maxsize=4096)
    def shapes(area):
        pairs = [(area // y, y) for y in range((area + w - 1) // w, h + 1)
                 if area % y == 0]
        require(pairs, "clip has no shape in this output")
        return pairs

    for seq, phase in frames.items():
        row = Counter(frames=1)
        if seq in clips or seq in damage:
            events = sorted(clips.get(seq, []))
            areas = [a for _, a in events]
            require(sum(areas) == damage.get(seq), f"incomplete scene frame {seq}")
            row["scenes"] = 1
            if sum(areas) > canvas:
                row["over"] = 1
                last = areas[-1]
                if canvas - last <= 128 * 1024:
                    row["bounded"] = 1
                    require(len({ts for ts, _ in events}) == len(events), "ambiguous clip order")
                    if all(y == h for x, y in shapes(last)):
                        row["full_height"] = 1
                        width = last // h
                        for area in areas[:-1]:
                            possible = shapes(area)
                            if all(x <= width for x, _ in possible):
                                bound = min(max(0, x + width - w) * y for x, y in possible)
                                row["single"] += 1
                                row["positive"] += int(bound > 0)
                                row["pixels"] += bound
        counts[phase].update(row)
        counts["ALL"].update(row)
    unmatched = len((set(clips) | set(damage)) - set(frames))
    print(folder.name, f"{w}x{h}", "unmatched scene IDs", unmatched)
    columns = "frames scenes over bounded full_height single positive pixels".split()
    print("phase", *columns, sep="\t")
    for name in [n for n in counts if n != "ALL"] + ["ALL"]:
        print(name, *(counts[name][k] for k in columns), sep="\t")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("--phases", type=Path)
    args = parser.parse_args()
    try:
        analyze(args.capture, args.phases)
    except (OSError, KeyError, TypeError, ValueError) as error:
        sys.exit(f"Analysis unavailable: {error}")
