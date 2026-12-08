"""Per-window cost statistics from compositor spans for the diagnosis layer."""

from bisect import bisect_left
from collections import Counter, defaultdict

from . import spanmap

INSTANT_KINDS = {
    "key-dispatch",
    "key-delivery-surface",
    "pointer-dispatch",
    "pointer-button-dispatch",
    "pointer-delivery-surface",
    "output-frame",
    "surface-owner",
    "surface-client",
    "surface-applied",
    "surface-buffer",
    "surface-buffer-geometry",
    "frame-surface",
    "profile-auto-trigger",
}
KINDS = frozenset(spanmap.SPANS) | frozenset(spanmap.OPTIONAL) | INSTANT_KINDS


def stamp(event):
    return round(event["ts"] * 1000)


def arg(event, index):
    return event.get("args", {}).get(f"arg{index}", 0) or 0


class Context:
    """Time-sorted spans and instants of the compositor plus identity lookups."""

    def __init__(self, events, capture, session, samples, frames, loss=0):
        self.capture, self.session, self.samples, self.frames = capture, session, samples, frames
        self.loss = loss
        self.spans = sorted(
            (event for event in events if event.get("ph") == "X"),
            key=lambda event: (stamp(event), -event["dur"]),
        )
        self.instants = defaultdict(list)

        for event in events:
            if event.get("ph") != "X":
                self.instants[event["name"]].append(event)

        for rows in self.instants.values():
            rows.sort(key=stamp)

        every = self.spans + [e for rows in self.instants.values() for e in rows]
        first = min((stamp(e) for e in every), default=0)
        self.start = capture.get("start_mono_ns") or first
        self.end = self.start + capture["duration_ns"]
        handlers = Counter(s["tid"] for s in self.spans if s["name"] == "event-handler")
        self.main_tid = handlers.most_common(1)[0][0] if handlers else None
        self.exclusive = exclusive_times(self.spans)
        self.starts = [stamp(s) for s in self.spans]
        self.identities = build_identities(self)

    def window_spans(self, begin, end):
        low = bisect_left(self.starts, begin)
        high = bisect_left(self.starts, end)

        return [(i, self.spans[i]) for i in range(low, high)]

    def window_instants(self, name, begin, end):
        return [e for e in self.instants.get(name, ()) if begin <= stamp(e) < end]

    def refresh_hz(self):
        rows = [
            o["refresh_mhz"] / 1000 for o in self.session.get("outputs", []) if o.get("refresh_mhz")
        ]
        return max(rows, default=None)

    def identify(self, surface):
        return self.identities.get(surface, {"surface": surface, "label": f"? #{surface}"})


def exclusive_times(spans):
    """Self time per span: duration minus nested children on the same thread."""
    times = {}
    stacks = defaultdict(list)

    for index, span in enumerate(spans):
        begin = stamp(span)
        end = begin + round(span["dur"] * 1000)
        stack = stacks[span["tid"]]

        while stack and stack[-1][1] <= begin:
            stack.pop()

        times[index] = end - begin

        if stack and end <= stack[-1][1]:
            times[stack[-1][0]] -= end - begin

        stack.append((index, end))

    return times


def build_identities(context):
    names = {}
    exes = {}

    for sample in context.samples:
        for process in sample["processes"]:
            names[process["pid"]] = process["name"]

            if process.get("exe"):
                exes[process["pid"]] = process["exe"]

    pids = {}
    apps = {}

    for span in context.spans:
        if span["name"] == "client-commit" and arg(span, 1):
            pids[arg(span, 0)] = arg(span, 1)

    for event in context.instants.get("surface-owner", ()):
        if arg(event, 1):
            pids[arg(event, 0)] = arg(event, 1)

    for frame in context.frames:
        for row in frame.get("surfaces", ()):
            if row.get("app_id"):
                apps[row["surface_id"]] = row["app_id"]

            owner = row.get("owner_pid") or (row.get("xwayland") or {}).get("producer_pid")

            if owner:
                pids.setdefault(row["surface_id"], owner)

    rows = {}

    for surface in set(pids) | set(apps):
        pid = pids.get(surface)
        app = apps.get(surface) or names.get(pid)
        rows[surface] = {
            "surface": surface,
            "app_id": apps.get(surface),
            "pid": pid,
            "process": names.get(pid),
            "exe": exes.get(pid),
            "label": f"{app or '?'} #{surface}" + (f" (pid {pid})" if pid else ""),
        }

    return rows


def window_stats(context, begin, end):
    """Cost by stage, kind and surface inside [begin, end) on the main thread."""
    seconds = max((end - begin) / 1e9, 1e-9)
    stages = defaultdict(lambda: {"cpu": 0, "wait": 0})
    names = defaultdict(int)
    commits = defaultdict(lambda: {"count": 0, "total": 0, "max": 0})
    uploads = defaultdict(lambda: {"count": 0, "full": 0, "total": 0})
    busy = 0

    for index, span in context.window_spans(begin, end):
        name = span["name"]
        kind = spanmap.kind(name)
        own = max(context.exclusive[index], 0)
        full = round(span["dur"] * 1000)

        if span["tid"] == context.main_tid and name == "event-handler":
            busy += full

        if span["tid"] == context.main_tid and kind in ("cpu", "wait"):
            stages[spanmap.stage(name)][kind] += own
            names[name] += own

        if name == "client-commit":
            row = commits[arg(span, 0)]
            row["count"] += 1
            row["total"] += full
            row["max"] = max(row["max"], full)

        if name in ("surface-full-upload", "surface-damage-upload"):
            row = uploads[arg(span, 0)]
            row["count"] += 1
            row["full"] += name == "surface-full-upload"
            row["total"] += full

    return {
        "begin": begin,
        "end": end,
        "seconds": seconds,
        "busy_ns": busy,
        "busy_cpu": busy / 1e9 / seconds,
        "stages": {key: dict(value) for key, value in stages.items()},
        "names": dict(names),
        "commits": dict(commits),
        "uploads": dict(uploads),
        "buffers": buffer_stats(context, begin, end),
        "frames": len(context.window_instants("output-frame", begin, end)),
    }


def buffer_stats(context, begin, end):
    """Per surface: buffer kind, area, mean damaged pixels and full-damage share."""
    area = {}
    kinds = {}
    rows = defaultdict(lambda: {"samples": 0, "damage": 0, "full": 0})
    events = [
        e
        for name in ("surface-buffer", "surface-buffer-geometry")
        for e in context.instants.get(name, ())
        if begin <= stamp(e) < end
    ]

    for event in sorted(events, key=stamp):
        surface = arg(event, 0)

        if event["name"] == "surface-buffer":
            kinds[surface] = arg(event, 1) & 0xFFFFFFFF
            area[surface] = (arg(event, 3) >> 32) * (arg(event, 3) & 0xFFFFFFFF)
        elif area.get(surface):
            row = rows[surface]
            row["samples"] += 1
            row["damage"] += arg(event, 2)
            row["full"] += arg(event, 2) >= 0.95 * area[surface]

    return {
        surface: {
            "kind": {1: "shm", 2: "dmabuf", 3: "solid"}.get(kinds.get(surface), "unknown"),
            "area_px": area[surface],
            "mean_damage_px": row["damage"] / row["samples"],
            "full_share": row["full"] / row["samples"],
            "samples": row["samples"],
        }
        for surface, row in rows.items()
    }
