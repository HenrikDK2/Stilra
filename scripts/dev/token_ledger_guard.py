"""Information-loss guards and simulator validation (`token_ledger.py guards|validate`).

A token lever that hides information shows up as more work later: the same path or command read
again, a call repeated after a refusal or an empty result, gates failing at merge. `guards`
prints these rates per session so before/after ledgers can be compared next to their cost;
`validate` checks the replay assumptions on the recorded ledger itself.
"""

import collections
import re
import subprocess

from token_ledger_walk import fit_ratios, isolated_steps

READS = ("docs", "file reads")
MISS_BYTES = 200
NEAR = 3
FAILED = re.compile(
    r"\b([A-Z][A-Z0-9]{1,6})\b(?: [\w#]+){0,3}? (?:merge |gate(?: #\d)? )?FAILED|"
    r"\b([A-Z][A-Z0-9]{1,6}) failed gate|\b([A-Z][A-Z0-9]{1,6}) landed .*gate-failed"
)
MERGED = re.compile(r"^lead: ([A-Z][A-Z0-9]{1,6}) MERGED")


def session_guards(calls):
    """Counters: reads, re-reads, near re-reads, retries, misses followed by a retry, refusals."""
    out = collections.Counter()
    last_read, last_use, step, last_result = {}, {}, 0, None

    for call in calls:
        step += 1
        uses = [e for e in call.events if e.kind == "tool_use"]
        results = [e for e in call.events if e.kind == "tool_result"]

        for event in results:
            out["refusals"] += event.cls == "refusal"
            out["errors"] += event.cls == "error"
            out["results"] += 1

        for event in uses:
            if not event.key:
                continue

            if event.cls in READS:
                out["reads"] += 1

                if event.key in last_read:
                    out["re-reads"] += 1
                    out["near re-reads"] += step - last_read[event.key] <= NEAR

                last_read[event.key] = step

            if step - last_use.get(event.key, -NEAR - 1) <= NEAR:
                out["retries"] += 1

            last_use[event.key] = step

        for event in call.events:
            if event.kind == "tool_result":
                last_result = event
            elif event.kind == "tool_use" and last_result is not None:
                small = last_result.bytes < MISS_BYTES and last_result.cls in READS
                small |= last_result.cls in ("error", "refusal")
                out["miss then retry"] += small and last_result.name == event.name
                last_result = None

    out["calls"] = len(calls)

    return out


def gate_first_merge(ref="origin/main", since="2026-12-08"):
    """(merged tags, merged without an earlier FAILED gate/merge) from lead commit subjects."""
    log = subprocess.run(
        ["git", "log", ref, f"--since={since}", "--reverse", "--format=%s"],
        capture_output=True,
        text=True,
        check=False,
    ).stdout

    return first_merge(log.splitlines())


def first_merge(subjects):
    """Oldest first: (merged tags, how many merged without an earlier FAILED mention)."""
    failed, merged, green = set(), [], 0

    for subject in subjects:
        for match in FAILED.finditer(subject):
            failed.add(next(group for group in match.groups() if group))

        found = MERGED.match(subject)

        if found:
            merged.append(found.group(1))
            green += found.group(1) not in failed

    return merged, green


def guards(sessions):
    lines = ["session  calls reads re-read near retry miss>retry refusal error  (per 100 calls)"]
    total = collections.Counter()

    for session, calls in sorted(sessions.items()):
        g = session_guards(calls)
        total.update(g)
        lines.append(_guard_line(session, g))

    lines.append(_guard_line("total", total))
    merged, green = gate_first_merge()

    if merged:
        lines.append(
            f"gate green at first merge: {green}/{len(merged)} ({green / len(merged):.0%})"
        )

    return lines


def _guard_line(name, g):
    per = 100 / (g["calls"] or 1)

    return (
        f"{name:<8} {g['calls']:5d} {g['reads'] * per:5.1f} {g['re-reads'] * per:7.1f} "
        f"{g['near re-reads'] * per:4.1f} {g['retries'] * per:5.1f} "
        f"{g['miss then retry'] * per:10.1f} "
        f"{g['refusals'] * per:7.1f} {g['errors'] * per:5.1f}"
    )


def validate(sessions):
    """Replay assumptions checked on the ledger: additive cache and bytes->tokens out of sample."""
    lines, pairs, exact = [], 0, 0

    for calls in sessions.values():
        for prev, call in zip(calls, calls[1:]):
            if call.cause or call.compacted or call.gap > 300:
                continue

            pairs += 1
            expected = prev.row.cache_read + prev.row.cache_write + prev.row.input
            exact += abs(call.row.cache_read - expected) <= 0.01 * expected

    lines.append(f"additive cache: read[j+1] = context[j] within 1 % on {exact}/{pairs} warm steps")
    steps = sorted(
        (s for calls in sessions.values() for s in isolated_steps(calls)), key=lambda s: s[3]
    )
    half = len(steps) // 2
    train, test = steps[:half], steps[half:]

    if len(train) < 5:
        return lines + [f"bytes/token: {len(steps)} isolated steps, too few to validate"]

    ratios = fit_ratios(train)
    fitted = ", ".join(f"{s.removeprefix('result:')} {r:.2f}" for s, r in sorted(ratios.items()))
    lines.append(f"bytes/token fitted on the first {half} isolated steps: {fitted}")
    by_source = collections.defaultdict(lambda: [0, 0.0, 0.0])

    for source, size, measured, _ in test:
        by_source[source][0] += 1
        by_source[source][1] += size / ratios.get(source, ratios["*"])
        by_source[source][2] += measured

    lines.append("held-out steps: source, n, predicted Ktok, measured Ktok, error")

    for source, (n, predicted, measured) in sorted(by_source.items(), key=lambda kv: -kv[1][2])[:8]:
        error = predicted / measured - 1 if measured else 0
        lines.append(
            f"  {source:<34} {n:5d} {predicted / 1e3:8.1f} {measured / 1e3:8.1f} {error:+6.1%}"
        )

    predicted = sum(v[1] for v in by_source.values())
    measured = sum(v[2] for v in by_source.values())
    lines.append(f"  all {len(test)} held-out steps: {predicted / measured - 1:+.1%}")

    return lines
