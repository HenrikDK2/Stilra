"""Append `ts name seconds exit` rows to `<target>/logs/timings.tsv`."""

from pathlib import Path
import time


def record(target, name, seconds, code):
    """Never fails the caller: a timing row is a convenience, not a gate."""
    path = Path(target) / "logs" / "timings.tsv"

    try:
        path.parent.mkdir(parents=True, exist_ok=True)

        with path.open("a") as out:
            out.write(f"{int(time.time())}\t{name}\t{seconds:.1f}\t{code}\n")
    except OSError:
        pass
