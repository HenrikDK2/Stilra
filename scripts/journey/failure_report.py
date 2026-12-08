"""Print a failed journey run as an excerpt and keep the full output in a log file."""

import re
import sys
import tempfile

# Lines that usually name the first cause, kept even when they sit before the tail.
CAUSE = re.compile(r"level=(?:Warn|Error)|panicked|AssertionError|Error:|Timeout")
TAIL_LINES = 40
CAUSE_LINES = 8
LINE_WIDTH = 220


def excerpt(output):
    """Return the first cause lines and the last lines of `output`, with an omission count."""
    lines = output.splitlines()

    if len(lines) <= TAIL_LINES + CAUSE_LINES:
        return output

    head = lines[:-TAIL_LINES]
    causes = [line[:LINE_WIDTH] for line in head if CAUSE.search(line)][:CAUSE_LINES]
    omitted = len(head) - len(causes)

    return "\n".join([*causes, f"... {omitted} lines omitted", *lines[-TAIL_LINES:]])


def report(renderer, case, status, progress, logs):
    """Write the full run to a log file and print the excerpt and the file's path."""
    output = (progress + b"\n" + logs).decode(errors="replace")

    with tempfile.NamedTemporaryFile(
        "w", prefix=f"journey-{renderer}-{case}-", suffix=".log", delete=False
    ) as log:
        log.write(output)

    print(excerpt(output), file=sys.stderr)
    frame = re.search(r"^failure frame: (\S+)", output, re.MULTILINE)
    crop = f", frame {frame[1]}" if frame else ""
    print(f"{renderer} {case} FAILED ({status}), full output {log.name}{crop}", flush=True)
