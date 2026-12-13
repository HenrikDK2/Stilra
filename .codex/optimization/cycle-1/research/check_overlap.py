"""Diagnostic upper bound on one-box area for a single output. No timing claims."""
from collections import defaultdict
import json
from pathlib import Path
import sys

capture = Path(sys.argv[1])
canvas = int(sys.argv[2]) * int(sys.argv[3])
row = next(line for line in (capture / "stress.md").read_text().splitlines() if line.startswith("| actions |"))
start, end = map(int, row.split("|")[2:4])
frames = [json.loads(line) for line in (capture / "frames.jsonl").open()]
assert len({frame["output"] for frame in frames}) == 1
ids = {frame["frame"] for frame in frames if start <= frame["frame_ns"] < end}
clips = defaultdict(list)
for event in json.load((capture / "wm.trace.json").open())["traceEvents"]:
    if event.get("name") != "scene-cover":
        continue
    args = event["args"]
    if args["arg3"] in ids:
        clips[args["arg3"]].append((event["ts"], args["arg0"]))
rows = {key: [area for _, area in sorted(events)] for key, events in clips.items()}
over = {key: a for key, a in rows.items() if sum(a) > canvas}
print("action frames", len(ids), "with scene cover", len(rows))
for slack in (0, 128 * 1024, canvas):
    subset = {key: a for key, a in over.items() if canvas - max(a) <= slack}
    print("slack", slack, "frames", len(subset), "minimum repeated pixels",
          sum(sum(a) - canvas for a in subset.values()), "largest last",
          sum(a[-1] == max(a) for a in subset.values()))

# The trace records only areas. Enumerate all possible integer shapes.
width, height = map(int, sys.argv[2:4])


def shapes(area):
    return [(area // h, h) for h in range(1, height + 1)
            if area > 0 and area % h == 0 and area // h <= width]


bounds = []
eligible = 0
for areas in over.values():
    if canvas - areas[-1] > 128 * 1024:
        continue
    final = shapes(areas[-1])
    if not final or any(h != height for _, h in final):
        continue
    eligible += 1
    last_width = final[0][0]
    for earlier in areas[:-1]:
        candidates = shapes(earlier)
        # A wider rect may straddle both sides, requiring a split.
        if not candidates or any(w > last_width for w, _ in candidates):
            continue
        bounds.append(min(max(0, w + last_width - width) * h for w, h in candidates))
print("full-height last", eligible, "single-piece candidates", len(bounds),
      "positive minima", sum(b > 0 for b in bounds), "pixels", sum(bounds))
