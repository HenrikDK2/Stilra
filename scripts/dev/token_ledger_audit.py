"""Metrics and ranked amplification sources of a ledger (`token_ledger.py summary|audit|replay`).

Attribution: each call's cache read is split between the fixed prefix (first context of the
segment, or the compaction floor) and every event still resident, in proportion to event bytes
scaled to the measured context; its cache write goes to the events it sees first, or to the cause
when the cache broke; its output to the tool it called. A source's cost is therefore what carrying
it costs on every later call. The trigger lens charges every call of a turn to what started it.
"""

import argparse
import collections
import statistics

from token_ledger import load_all
from token_ledger_replay import replay
from token_ledger_walk import family, fit_ratios, isolated_steps, label, short, tokens_of, usd, walk

# Source prefix -> (lever text, replay spec). Specs are the smallest change the lever stands for.
LEVERS = (
    (
        "compaction summary",
        "lead: handoff + fresh session at 150K (60K floor, 10-call ramp)",
        "rotate:150000=60000",
    ),
    ("fixed prefix", "deny unused tool schemas/skills/MCP blocks (-10K prefix)", "prefix:-10000"),
    (
        "result:ReadNotifications",
        "notification digest: one line per event (600 B)",
        "shrink:result:ReadNotifications=600",
    ),
    ("notification", "batch notification turns within 5 min", "batch-notify:300"),
    (
        "result:archive_session",
        "archive wrapper prints one line (200 B)",
        "shrink:result:archive_session=200",
    ),
    (
        "result:list_sessions",
        "never list_sessions; journal/get_session (2 KB)",
        "shrink:result:list_sessions=2000",
    ),
    (
        "result:list_events",
        "list_events kinds=result + digest (2 KB)",
        "shrink:result:list_events=2000",
    ),
    (
        "result:Bash:command output",
        "cap command output at 2 KB, rest to .target/logs",
        "shrink:result:Bash:command output=2000",
    ),
    (
        "result:Bash:file reads",
        "bounded reads (read.py ranges, 2 KB)",
        "shrink:result:Bash:file reads=2000",
    ),
    ("result:Bash:docs", "doc lookups by section (2 KB)", "shrink:result:Bash:docs=2000"),
    ("turn:notification", "batch notification turns within 5 min", "batch-notify:300"),
    (
        "turn:hook",
        "Stop/PreToolUse hooks: one precise reason, <= 2 calls per hook turn",
        "trim-turns:hook=2",
    ),
    ("call:ReadNotifications", "batch notification turns within 5 min", "batch-notify:300"),
    ("call:ToolSearch", "preload used deferred tools (no ToolSearch)", "drop-calls:ToolSearch"),
    ("result:Read", "Read with offset/limit (4 KB)", "shrink:result:Read=4000"),
    (
        "result:ExitPlanMode",
        "no plan mode in lead (plan file echo)",
        "shrink:result:ExitPlanMode=300",
    ),
    ("result:ToolSearch", "preload used deferred tools (no ToolSearch)", "drop-calls:ToolSearch"),
    ("result:get_session", "get_session digest (1 KB)", "shrink:result:get_session=1000"),
    ("result:Agent", "subagent digest <= 2 KB", "shrink:result:Agent=2000"),
    (
        "input:create_session",
        "briefs carry task facts only (1.5 KB)",
        "shrink:input:create_session=1500",
    ),
    ("input:Write", "Edit instead of full rewrites (2 KB)", "shrink:input:Write=2000"),
    (
        "cache break:ttl expiry",
        "fresh session + delta brief instead of resuming after idle",
        "nobreak:ttl expiry",
    ),
    (
        "cache break:prefix change",
        "keep tools/MCP/system stable mid-session",
        "nobreak:prefix change",
    ),
    ("reminder:", "trim harness reminders (deny unused listings)", "shrink:reminder:=200"),
    ("hook:", "hook context <= 200 B", "shrink:hook:=200"),
    ("refusal:", "refusals name the alternative (no retry call)", "shrink:refusal:=0"),
)


def attribute(sessions):
    """Source -> [tokens, usd]; plus trigger -> [calls, usd] and tool -> [calls, usd]."""
    sources = collections.defaultdict(lambda: [0.0, 0.0])
    triggers = collections.defaultdict(lambda: [0, 0.0, 0])
    tools = collections.defaultdict(lambda: [0, 0.0, 0])
    firsts = [calls[0].context for calls in sessions.values() if calls]
    prefix = min([c for c in firsts if c >= 5000] or [0])

    for calls in sessions.values():
        held, floor, floor_src = collections.Counter(), None, "start context"

        for call in calls:
            row = call.row
            cost = usd(row)

            for table, key in ((triggers, call.trigger), (tools, short(row.name))):
                table[key][0] += 1
                table[key][1] += cost
                table[key][2] += row.context

            new = collections.Counter()

            for event in call.events:
                new[label(event)] += event.bytes

            if call.compacted:
                held, floor, floor_src = collections.Counter(), None, "compaction summary"

            if floor is None:
                floor = row.context
                fixed = min(prefix, floor)
                target = {"fixed prefix": fixed, floor_src: floor - fixed}
            else:
                held += new
                target = {"cache break:" + call.cause: 1} if call.cause else new

            read_price = usd(row, read=1e6, write=0, output=0) - usd(row, read=0, write=0, output=0)
            write_price = usd(row, read=0, write=1e6, output=0) - usd(
                row, read=0, write=0, output=0
            )
            body = max(row.context - floor, 0)
            scale = body / (sum(held.values()) or 1)
            share = row.cache_read / (row.context or 1)
            base = min(floor, row.context)
            _add(sources, "fixed prefix", min(fixed, base) * share, read_price)
            _add(sources, floor_src, max(base - fixed, 0) * share, read_price)

            for source, size in held.items():
                _add(sources, source, size * scale * share, read_price)

            target = target or {"unattributed": 1}
            whole = sum(target.values())

            for source, size in target.items():
                _add(sources, source, row.cache_write * size / whole, write_price)

            _add(
                sources,
                "output:" + short(row.name),
                row.output,
                usd(row, 0, 0, 1e6) - usd(row, 0, 0, 0),
            )

    return sources, triggers, tools


def _add(table, source, tokens, price_per_million):
    table[source][0] += tokens
    table[source][1] += tokens * price_per_million / 1e6


def summary(sessions):
    lines = [
        "session  model  calls turns  first  mean  peak  read_M write_M out_K reas_K "
        "hit%  lat_s  $usd  breaks"
    ]
    total = collections.Counter()

    for session, calls in sorted(sessions.items()):
        if not calls:
            continue

        rows = [c.row for c in calls]
        ctx = [r.context for r in rows]
        sums = collections.Counter()

        for r in rows:
            sums.update(
                input=r.input,
                read=r.cache_read,
                write=r.cache_write,
                out=r.output,
                reas=r.reasoning,
                usd=usd(r),
                ctx=r.context,
            )

        breaks = collections.Counter(c.cause for c in calls if c.cause)
        latency = statistics.median(c.latency for c in calls)
        lines.append(
            f"{session:<8} {family(rows[-1].model):<6} {len(calls):5d} {calls[-1].turn:5d} "
            f"{ctx[0] / 1e3:5.0f}K {sum(ctx) / len(ctx) / 1e3:4.0f}K {max(ctx) / 1e3:4.0f}K "
            f"{sums['read'] / 1e6:7.1f} {sums['write'] / 1e6:7.2f} {sums['out'] / 1e3:5.0f} "
            f"{sums['reas'] / 1e3:6.0f} {100 * sums['read'] / (sums['ctx'] or 1):5.1f} "
            f"{latency:5.1f} {sums['usd']:6.2f}  "
            + ", ".join(f"{k} {v}" for k, v in breaks.most_common())
        )
        total.update(sums)
        total["calls"] += len(calls)

    lines.append(
        f"total calls {total['calls']} input {total['input']} cache_read {total['read']} "
        f"cache_write {total['write']} output {total['out']} reasoning {total['reas']} "
        f"hit {100 * total['read'] / (total['ctx'] or 1):.1f}% ${total['usd']:.2f}"
    )

    return lines


def lever_for(source):
    for prefix, text, spec in LEVERS:
        if source.startswith(prefix):
            return text, spec

    return "-", ""


def audit(sessions, top):
    """Ranked table over three lenses: resident sources (shares add to 100 %), plus turn triggers
    and call tools that have a lever (their cost overlaps the resident rows)."""
    sources, triggers, tools = attribute(sessions)
    whole = sum(v[1] for v in sources.values()) or 1
    rows = [(s, tokens, cost) for s, (tokens, cost) in sources.items()]

    for lens, table in (("turn:", triggers), ("call:", tools)):
        for name, (_count, cost, context) in table.items():
            if lever_for(lens + name)[1]:
                rows.append((lens + name, context, cost))

    lines = ["| # | source | Mtok | USD | share | lever | simulated saving |", "|" + "---|" * 7]

    for rank, (source, tokens, cost) in enumerate(sorted(rows, key=lambda r: -r[2])[:top], 1):
        text, spec = lever_for(source)
        saving = "-"

        if spec:
            before, after, *_ = replay(sessions, [spec])
            saving = f"${before - after:.2f} ({(before - after) / before:.1%}) `{spec}`"

        lines.append(
            f"| {rank} | {source} | {tokens / 1e6:.2f} | {cost:.2f} | "
            f"{cost / whole:.1%} | {text} | {saving} |"
        )

    for title, table in (("per turn trigger", triggers), ("per tool (call activity)", tools)):
        lines.append(f"\n{title}: calls, USD, share")

        for name, (count, cost, _) in sorted(table.items(), key=lambda kv: -kv[1][1])[:10]:
            lines.append(f"  {name:<28} {count:6d} {cost:9.2f} {cost / whole:6.1%}")

    return lines


def dead_context(sessions, ages=(10, 50, 200)):
    """Share of resident event tokens re-read on calls more than AGE calls after insertion."""
    carried = collections.Counter()

    for calls in sessions.values():
        ratios = fit_ratios(isolated_steps(calls))
        start = 0

        for call in calls:
            start = call.index if call.compacted else start
            end = next((c.index for c in calls[call.index + 1 :] if c.compacted), len(calls))
            tokens = sum(tokens_of(e, ratios) for e in call.events)
            later = end - call.index
            carried["all"] += tokens * later

            for age in ages:
                carried[age] += tokens * max(later - age, 0)

    return {age: carried[age] / (carried["all"] or 1) for age in ages}


def main(command, argv):
    parser = argparse.ArgumentParser(prog=f"token_ledger.py {command}")
    parser.add_argument("files", nargs="+")
    parser.add_argument("--raw", action="store_true", help="keep rows copied between sessions")
    parser.add_argument("--top", type=int, default=15)
    parser.add_argument("--lever", action="append", default=[], help="replay spec, repeatable")
    args = parser.parse_args(argv)
    sessions = walk(load_all(args.files, raw=args.raw))

    if command == "summary":
        print("\n".join(summary(sessions)))
    elif command == "audit":
        print("\n".join(audit(sessions, args.top)))
        dead = dead_context(sessions)
        print(
            "dead context (share of carried event tokens re-read > N calls after insertion): "
            + ", ".join(f">{age}: {share:.0%}" for age, share in dead.items())
        )
    elif command == "replay":
        before, after, calls, kept = replay(sessions, args.lever)
        print(f"${before:.2f} -> ${after:.2f} ({after / before - 1:+.1%}), calls {calls} -> {kept}")
    elif command in ("guards", "validate"):
        import token_ledger_guard

        print("\n".join(getattr(token_ledger_guard, command)(sessions)))
    else:
        raise SystemExit(f"unknown command {command!r}")

    return 0
