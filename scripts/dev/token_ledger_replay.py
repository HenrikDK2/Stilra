"""Counterfactual cost of a lever, replayed on a recorded ledger.

Levers (several may be combined):
    shrink:SOURCE=BYTES   cap every event whose source starts with SOURCE at BYTES (0 drops it)
    drop-calls:TOOL       remove calls whose first tool is TOOL, with their inputs and results
    batch-notify:SECONDS  a notification turn starting within SECONDS of the previous one (no user
                          turn between) loses its ReadNotifications call and its closing text call;
                          the notification results still arrive (batched)
    prefix:-TOKENS        shrink the fixed prefix of every call by TOKENS (or -N%)
    trim-turns:TRIGGER=N  turns started by TRIGGER ('hook', 'notification') keep their first N calls
    rotate:LIMIT=FLOOR    once resident context exceeds LIMIT tokens, continue in a fresh session
                          holding FLOOR tokens (prefix + handoff brief), written once, plus a
                          re-orientation ramp of RAMP_CALLS calls
    nobreak:CAUSE         calls that rewrote the cache for CAUSE ('ttl expiry', 'prefix change',
                          'model switch') write only their new events instead

Assumptions: timestamps, compaction points and the compaction summary are unchanged; removed
bytes cost tokens at the bytes/token ratio fitted per source (`fit_ratios`); a removed call takes
the output and its tool results along unless batched; what the remaining calls do is unchanged.
"""

import re

from token_ledger_walk import fit_ratios, isolated_steps, label, tokens_of, usd

# A rotated session re-orients before it works: calls at the floor context, each writing new
# state and producing output (estimate from fresh lead starts: 5-10 reads of handoff/state).
RAMP_CALLS, RAMP_WRITE, RAMP_OUTPUT = 10, 3000, 500


def parse(specs):
    levers = []

    for spec in specs:
        kind, _, arg = spec.partition(":")

        if kind == "shrink":
            source, _, cap = arg.rpartition("=")
            levers.append(("shrink", source, int(cap)))
        elif kind in ("drop-calls", "nobreak"):
            levers.append((kind, arg, 0))
        elif kind == "trim-turns":
            trigger, _, keep = arg.rpartition("=")
            levers.append((kind, trigger, int(keep)))
        elif kind == "rotate":
            limit, _, floor = arg.partition("=")
            levers.append((kind, float(limit), float(floor)))
        elif kind == "batch-notify":
            levers.append((kind, "", float(arg)))
        elif kind == "prefix":
            percent = arg.endswith("%")
            levers.append(("prefix", "%" if percent else "", abs(float(arg.rstrip("%")))))
        else:
            raise SystemExit(f"unknown lever {spec!r}; see token_ledger_replay.py")

    return levers


def _dropped(calls, levers):
    """Call index -> keep its tool results (batched) or not."""
    dropped = {}

    for kind, arg, value in levers:
        if kind == "trim-turns":
            seen = {}

            for call in calls:
                if call.trigger.startswith(arg):
                    seen[call.turn] = seen.get(call.turn, 0) + 1

                    if seen[call.turn] > value:
                        dropped[call.index] = False

        if kind == "drop-calls":
            for call in calls:
                if re.fullmatch(arg, call.row.name.removeprefix("mcp__claude-code-remote__")):
                    dropped[call.index] = False

        if kind == "batch-notify":
            last = None
            turns = {}

            for call in calls:
                turns.setdefault(call.turn, []).append(call)

            for turn in turns.values():
                head = turn[0]

                if head.trigger == "user message":
                    last = None
                elif head.trigger == "notification":
                    if last is not None and head.row.ts - last <= value:
                        for call in turn:
                            if call.row.name == "ReadNotifications":
                                dropped[call.index] = True

                        if len(turn) > 1 and turn[-1].row.name == "text":
                            dropped.setdefault(turn[-1].index, False)

                    last = head.row.ts

    return dropped


def _shrunk(event, levers):
    size = event.bytes

    for kind, source, cap in levers:
        if kind == "shrink" and label(event).startswith(source):
            size = min(size, cap)

    return size


def replay_session(calls, levers, ratios=None):
    """(cost before, cost after, calls before, calls after) of one session."""
    ratios = ratios or fit_ratios(isolated_steps(calls))
    dropped = _dropped(calls, levers)
    prefix = [(arg, value) for kind, arg, value in levers if kind == "prefix"]
    unbroken = {arg for kind, arg, _ in levers if kind == "nobreak"}
    rotate = next(((a, v) for kind, a, v in levers if kind == "rotate"), None)
    before = after = 0.0
    removed_old = removed_new = deferred = 0.0

    for call in calls:
        row = call.row
        before += usd(row)

        if call.compacted:
            removed_old = deferred = 0.0

        owner = call.index - 1

        for event in call.events:
            own = event.kind in ("call", "tool_use", "tool_result") and owner in dropped
            gone = own and (event.kind != "tool_result" or not dropped[owner])
            cut_bytes = event.bytes if gone else event.bytes - _shrunk(event, levers)
            removed_new += tokens_of(event, ratios, cut_bytes)

        if call.index in dropped:
            deferred += max(row.cache_write - removed_new, 0)
            removed_old, removed_new = removed_old + removed_new, 0.0
            continue

        cut = sum(row.context * v / 100 if a == "%" else v for a, v in prefix)
        read, write = row.cache_read, row.cache_write

        if rotate and row.context - removed_old - removed_new > rotate[0]:
            removed_old, removed_new, deferred = row.context - rotate[1], 0.0, 0.0
            after += usd(row, read=0, write=max(rotate[1] - cut, 0))
            ramp = usd(row, read=rotate[1], write=RAMP_WRITE, output=RAMP_OUTPUT)
            after += RAMP_CALLS * ramp
            continue

        if call.cause and call.cause not in unbroken:
            write -= removed_old + removed_new + deferred + cut
        elif call.cause in unbroken:
            fresh = sum(tokens_of(e, ratios, _shrunk(e, levers)) for e in call.events)
            fresh += calls[call.index - 1].row.output if call.index else 0
            read, write = row.context - removed_old - removed_new - cut - fresh, fresh
        else:
            read -= removed_old + deferred + cut
            write += deferred - removed_new

        after += usd(row, read=max(read, 0), write=max(write, 0))
        removed_old, removed_new, deferred = removed_old + removed_new, 0.0, 0.0

    return before, after, len(calls), len(calls) - len(dropped)


def replay(sessions, specs):
    """Totals over sessions: cost before/after, calls before/after."""
    levers = parse(specs)
    ratios = fit_ratios([s for calls in sessions.values() for s in isolated_steps(calls)])
    totals = [0.0, 0.0, 0, 0]

    for calls in sessions.values():
        for i, value in enumerate(replay_session(calls, levers, ratios)):
            totals[i] += value

    return tuple(totals)
