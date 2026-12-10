"""Short gate summary: at most five lines on stdout, failure excerpts in a log.

    gate FAILED (full): 1613.3 s
      lint     ok               250.0 s  .target/logs/gate-lint.log
      tests    ok               367.5 s  .target/logs/gate-tests.log
      journey  FAILED exit 1   1609.6 s  .target/logs/gate-journey.log
      failed: journey 2: vulkan windows, +1 more; excerpts .target/logs/gate-summary.log

The header and the stage rows keep the format `known_red.stages` parses for scripts/dev/merge
(the last token of a row is its log). One trailing line names what failed in every failed
stage (journey runs, test names or lint rules) and points at the excerpts. Exit status stays
the only verdict to act on.
"""

import re

FAILURE = re.compile(r"(?i)\b(?:FAIL|FAILED|error|panicked|SIGABRT|TIMEOUT)\b")
JOURNEY_RUN = re.compile(r"^(software|vulkan) (\S+(?: \S+)?) FAILED\b")
TEST = re.compile(r"^test (\S+) \.\.\. FAILED")
LINT = re.compile(r"^lint: \d+ rules? failed: (.*)")
WIDTH = 120


def excerpt(log, limit=12):
    """Failure lines of a stage log, or its tail when nothing matches."""
    lines = log.read_text(errors="replace").splitlines()

    if len(lines) <= limit:
        return lines

    hits = [line.rstrip()[:160] for line in lines if FAILURE.search(line)]

    return (hits or lines)[-limit:]


def joined(names, width=WIDTH):
    """Count and names (`3: a, b, +1 more`), at most `width` characters when one name fits."""
    names = list(dict.fromkeys(names))

    for count in range(len(names), 0, -1):
        more = f", +{len(names) - count} more" if count < len(names) else ""

        if len(text := f"{len(names)}: " + ", ".join(names[:count]) + more) <= width:
            return text

    return f"{len(names)}: +{len(names)} more"


def failed(name, log):
    """`name` and what failed in its stage log."""
    lines = log.read_text(errors="replace").splitlines()

    if runs := [" ".join(m.groups()) for line in lines if (m := JOURNEY_RUN.match(line))]:
        return f"{name} {joined(runs)}"

    if tests := [m.group(1) for line in lines if (m := TEST.match(line))]:
        return f"{name} {joined(tests)}"

    if rules := [m.group(1) for line in lines if (m := LINT.match(line))]:
        return f"{name} {joined(rules[-1].split(', '))}"

    hits = [line.strip() for line in lines if FAILURE.search(line)] or lines[-1:] or ["no output"]

    return f"{name} {hits[-1][:WIDTH]}"


def render(verdict, scope, seconds, skipped, results, details):
    """Return (stdout lines, detail lines). `results`: name -> (code, seconds, log, note)."""
    skip = f"; no {', '.join(skipped)}" if skipped else ""
    lines = [f"gate {verdict} ({scope}): {seconds:.1f} s{skip}"]
    detail = []
    failures = []
    flaky = []

    for name, (code, stage_seconds, log, note) in results.items():
        state = note.split(" ")[0] if note else ("ok" if not code else f"FAILED exit {code}")
        lines.append(f"  {name:8} {state:14} {stage_seconds:7.1f} s  {log or note}")

        if note.startswith("FLAKY"):
            flaky.append(f"{name} {note.removeprefix('FLAKY ')}")

        if code:
            failures.append(failed(name, log))
            detail.append(f"{name}: {log}")
            detail.extend(f"    {line}" for line in excerpt(log))

    if flaky:
        lines.append(f"  flaky (failed in the parallel run, passed alone): {'; '.join(flaky)}")

    if failures:
        lines.append(f"  failed: {'; '.join(failures)}; excerpts {details}")

    return lines, detail
