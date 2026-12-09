"""Per-surface commit rate and wake attribution (`surface-commit`, `event-handler`).

`surface-queued` only fires for fence- or timing-deferred commits; `surface-commit` fires for
every validated commit, so desync-subsurface and immediate commits show up. Flag bits are
documented in docs/performance/trace-contract.md. Wake attribution joins each commit to the
main-loop `event-handler` span that contains it: a wake that carries no commit is a frame, GPU
or timer wake, not a client one.
"""

from bisect import bisect_right
from collections import Counter, defaultdict

from . import spanmap

KINDS = ("none", "shm", "dmabuf", "solid")


def arg(event, index):
    return event.get("args", {}).get(f"arg{index}", 0) or 0


def decode(flags):
    return {
        "kind": KINDS[flags & 3],
        "fenced": bool(flags >> 2 & 1),
        "subsurface": bool(flags >> 3 & 1),
        "sync": bool(flags >> 4 & 1),
        "held": bool(flags >> 5 & 1),
    }


def wake_table(handlers, seconds):
    tokens = Counter(arg(event, 0) for event in handlers)

    return [
        {
            "token": token,
            "source": spanmap.token_name(token),
            "count": count,
            "per_s": count / seconds,
        }
        for token, count in tokens.most_common(16)
    ]


def summarize(events, apps, seconds, applied=None, presented=None):
    """Rows by surface and client; `apps` maps surface id to app id, `presented` counts frames."""
    commits = events.get("surface-commit", ())
    handlers = sorted(
        (e for e in events.get("event-handler", ()) if "dur" in e), key=lambda e: e["ts"]
    )

    if not handlers or seconds <= 0:
        return None

    starts = [e["ts"] for e in handlers]
    applied = {surface: len(gens) for surface, gens in (applied or {}).items()}
    surfaces = defaultdict(
        lambda: {"commits": 0, "wakes": set(), "kinds": Counter(), "flags": Counter(), "pid": 0}
    )
    clients = defaultdict(lambda: {"commits": 0, "wakes": set(), "surfaces": set()})

    for event in commits:
        surface, pid = arg(event, 0), arg(event, 1)
        flags = decode(arg(event, 2))
        index = bisect_right(starts, event["ts"]) - 1
        inside = index >= 0 and event["ts"] <= starts[index] + handlers[index]["dur"]
        row = surfaces[surface]
        row["commits"] += 1
        row["pid"] = pid or row["pid"]
        row["kinds"][flags["kind"]] += 1

        for key in ("fenced", "subsurface", "sync", "held"):
            row["flags"][key] += flags[key]

        client = clients[pid]
        client["commits"] += 1
        client["surfaces"].add(surface)

        if inside:
            row["wakes"].add(index)
            client["wakes"].add(index)

    wake_rows = wake_table(handlers, seconds)
    carrying = set().union(*(client["wakes"] for client in clients.values()))
    total = len(commits)

    def surface_row(surface, row):
        count = row["commits"]
        wakes = len(row["wakes"])

        return {
            "surface_id": surface,
            "app_id": apps.get(surface),
            "pid": row["pid"],
            "commits": count,
            "commits_per_s": count / seconds,
            "wakes": wakes,
            "commits_per_wake": count / wakes if wakes else None,
            "applied": applied.get(surface, 0),
            "coalesced": max(count - applied.get(surface, 0), 0),
            "kinds": dict(row["kinds"]),
            "flags": dict(row["flags"]),
        }

    def client_row(pid, row):
        wakes = len(row["wakes"])

        return {
            "pid": pid,
            "surfaces": len(row["surfaces"]),
            "commits": row["commits"],
            "commits_per_s": row["commits"] / seconds,
            "wakes": wakes,
            "wakes_per_s": wakes / seconds,
            "commits_per_wake": row["commits"] / wakes if wakes else None,
        }

    return {
        "window_s": seconds,
        "commits": total,
        "commits_per_s": total / seconds,
        "wakes": len(handlers),
        "wakes_per_s": len(handlers) / seconds,
        "wakes_without_commit": len(handlers) - len(carrying),
        "wake_tokens": wake_rows,
        **loop_turns(len(handlers), presented, total),
        "surfaces": sorted(
            (surface_row(s, r) for s, r in surfaces.items()), key=lambda r: -r["commits"]
        )[:12],
        "clients": sorted(
            (client_row(p, r) for p, r in clients.items()), key=lambda r: -r["commits"]
        )[:8],
    }


def loop_turns(turns, presented, commits):
    """Main-loop turns (one `event-handler` span each) per presented frame and per commit."""
    return {
        "presented_frames": presented,
        "turns_per_frame": turns / presented if presented else None,
        "turns_per_commit": turns / commits if commits else None,
    }


def turns_line(summary):
    per_frame, per_commit = summary.get("turns_per_frame"), summary.get("turns_per_commit")
    frames = (
        f"{per_frame:.1f} per presented frame ({summary['presented_frames']} presented)"
        if per_frame
        else "no presented frames"
    )
    commits = f"{per_commit:.1f} per client commit" if per_commit else "no client commits"

    return f"- Loop turns: {summary['wakes']} · {frames} · {commits}"


def markdown(summary):
    if not summary:
        return []

    lines = [
        "",
        "## Commit rate and wakes",
        "",
        f"- {summary['commits_per_s']:.0f} commits/s vs {summary['wakes_per_s']:.0f} loop "
        f"wakes/s · {summary['wakes_without_commit']} of {summary['wakes']} wakes carried no "
        "client commit (frame, GPU, timer or input wakes)",
        turns_line(summary),
        "- Wakes by token: "
        + ", ".join(
            f"{row['source']} ({row['token']}) {row['per_s']:.0f}/s"
            for row in summary["wake_tokens"][:5]
        ),
        "",
        "| Surface | pid | Commits/s | Wakes | Commits/wake | Applied | Coalesced | Buffer | "
        "Fenced | Subsurface (sync) | Held |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |",
    ]

    for row in summary["surfaces"]:
        app = (row["app_id"] or "?").replace("|", "&#124;")
        ratio = f"{row['commits_per_wake']:.2f}" if row["commits_per_wake"] else "—"
        kinds = "/".join(f"{k} {v}" for k, v in sorted(row["kinds"].items()))
        flags = row["flags"]
        lines.append(
            f"| {app} #{row['surface_id']} | {row['pid'] or '—'} | "
            f"{row['commits_per_s']:.1f} | {row['wakes']} | {ratio} | {row['applied']} | "
            f"{row['coalesced']} | {kinds} | {flags.get('fenced', 0)} | "
            f"{flags.get('subsurface', 0)} ({flags.get('sync', 0)}) | {flags.get('held', 0)} |"
        )

    lines.extend(["", "Per client: commits/s · loop wakes carrying a commit/s · commits/wake"])
    lines.extend(
        f"- pid {row['pid'] or '?'} · {row['commits_per_s']:.1f} commits/s · "
        f"{row['wakes_per_s']:.1f} wakes/s · "
        + (f"{row['commits_per_wake']:.2f}" if row["commits_per_wake"] else "—")
        + f" commits/wake · {row['surfaces']} surfaces"
        for row in summary["clients"]
    )

    return lines
