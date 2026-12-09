"""Perfetto flow arrows commit -> apply -> compose for the merged `trace.json`.

A client commit is `client-commit` (arg0 surface); the compositor stamps its wire time into the
matching `surface-applied` (arg2), which is the join key. The frame is the first `output-frame`
at or after the apply, the one that composed it. Flow ids are 1-based per commit; at most
`LIMIT` commits are drawn (evenly thinned) so a 2000 commits/s capture keeps trace.json small.
"""

LIMIT = 4000
CATEGORY = "commit-flow"


def stamp(event):
    return round(event["ts"] * 1000)


def arg(event, index):
    return event.get("args", {}).get(f"arg{index}", 0) or 0


def commit_flows(attribution, limit=LIMIT):
    commits = {(arg(e, 0), stamp(e)): e for e in attribution.get("client-commit", ())}
    frames = sorted(
        (e for e in attribution.get("flow", ()) if e["name"] == "output-frame"), key=stamp
    )
    applied = sorted(
        (e for e in attribution.get("flow", ()) if e["name"] == "surface-applied"), key=stamp
    )
    applied = [e for e in applied if (arg(e, 0), arg(e, 2)) in commits]

    if len(applied) > limit:
        step = len(applied) / limit
        applied = [applied[int(i * step)] for i in range(limit)]

    superseded = [e for e in attribution.get("flow", ()) if e["name"] == "surface-superseded"]
    base = max(len(applied), 0)

    # A cached sync-subsurface commit replaced before it applied: old commit -> replacing commit.
    for offset, event in enumerate(superseded[:limit], 1):
        old = commits.get((arg(event, 0), arg(event, 1)))
        new = commits.get((arg(event, 0), arg(event, 2)))

        if old and new:
            label = {"cat": CATEGORY, "name": "superseded", "id": base + offset}
            yield {**label, "ph": "s", "ts": old["ts"], "pid": old["pid"], "tid": old["tid"]}
            yield {
                **label,
                "ph": "f",
                "bp": "e",
                "ts": new["ts"],
                "pid": new["pid"],
                "tid": new["tid"],
            }

    starts = [stamp(frame) for frame in frames]
    cursor = 0

    for identifier, event in enumerate(applied, 1):
        commit = commits[arg(event, 0), arg(event, 2)]
        at = stamp(event)

        while cursor < len(starts) and starts[cursor] < at:
            cursor += 1

        base = {"cat": CATEGORY, "name": "commit", "id": identifier}
        yield {**base, "ph": "s", "ts": commit["ts"], "pid": commit["pid"], "tid": commit["tid"]}
        last = {"ts": event["ts"], "pid": event["pid"], "tid": event["tid"]}

        if cursor < len(frames):
            yield {**base, "ph": "t", **last}
            frame = frames[cursor]
            yield {
                **base,
                "ph": "f",
                "bp": "e",
                "ts": frame["ts"],
                "pid": frame["pid"],
                "tid": frame["tid"],
            }
        else:
            yield {**base, "ph": "f", "bp": "e", **last}
