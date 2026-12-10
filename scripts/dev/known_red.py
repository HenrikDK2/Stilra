"""Known-red journey list for the merge gate: which gate failures are tolerated base-red.

`scripts/dev/known-red.toml` lists `[[red]]` entries (journey, renderer sw|vk, first-red sha,
reason, owner, expires). `judge` splits a failed gate's journey failures into listed and
unlisted; listed entries that did not fail are stale, entries past `expires` excuse nothing.
"""

import datetime
import os
from pathlib import Path
import re
import tempfile
import tomllib

LIST = Path(__file__).resolve().parent / "known-red.toml"
RENDERER = {"sw": "software", "vk": "vulkan"}
ROW = re.compile(r"^\s{2}(lint|tests|journey)\s+(ok|cached|FAILED|FLAKY)\b(?:.*?\s(\S+))?\s*$")
FAILED = re.compile(r"^(\w+) (\S+) FAILED \((.*?)\), full output (\S+?)(?:, frame \S+)?$")
FLAKY = re.compile(r"^FLAKY (\S+) \(failed in the parallel run")
CAUSE = re.compile(r"AssertionError|panicked|Error:|Timeout|level=Error")


def load(path=None):
    path = path or os.environ.get("STILRA_KNOWN_RED") or LIST

    if not Path(path).exists():
        return []

    entries = tomllib.loads(Path(path).read_text(encoding="utf-8")).get("red", [])

    for entry in entries:
        entry["renderer"] = RENDERER.get(entry["renderer"], entry["renderer"])

    return entries


def stages(text):
    """Gate summary rows: {stage: (state, log path or None)}."""
    rows = {}

    for line in text.splitlines():
        row = ROW.match(line)

        if row:
            rows[row[1]] = (row[2], row[3])

    return rows


def failures(text):
    """Journey failures from the harness output: dicts with renderer, case, cause, log."""
    found = []
    lines = text.splitlines()
    start = 0
    flaky = {m[1] for line in lines if (m := FLAKY.match(line))}

    for number, line in enumerate(lines):
        match = FAILED.match(line.strip())

        if not match:
            continue

        causes = [item.strip() for item in lines[start:number] if CAUSE.search(item)]
        cause = causes[-1] if causes else (lines[number - 1].strip() if number else "")

        if match[2] in flaky:
            start = number + 1
            continue

        name = match[4]
        path = Path(tempfile.gettempdir()) / name
        found.append(
            {
                "renderer": match[1],
                "case": match[2],
                "cause": cause[:150],
                "log": str(path if path.exists() else name),
            }
        )
        start = number + 1

    return found


def expired(entries, today=None):
    today = today or datetime.date.today()

    return [e for e in entries if datetime.date.fromisoformat(str(e["expires"])) < today]


def judge(found, entries, today=None):
    """Return (unlisted, listed, stale entries); expired entries excuse nothing."""
    gone = expired(entries, today)
    live = {(e["journey"], e["renderer"]): e for e in entries if e not in gone}
    key = lambda item: (item["case"], item["renderer"])  # noqa: E731
    unlisted = [item for item in found if key(item) not in live]
    listed = [item for item in found if key(item) in live]
    failed = {key(item) for item in found}
    stale = [entry for pair, entry in live.items() if pair not in failed]

    return unlisted, listed, stale


def short(renderer):
    return {full: key for key, full in RENDERER.items()}.get(renderer, renderer)


def name(entry):
    return f"{entry['journey']}/{short(entry['renderer'])}"
