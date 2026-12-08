"""Prove journey cases fail first: `just break-check <case...> -- <patch>...`.

Each patch breaks product code. The tool applies one patch, runs the cases on
both renderers, requires a failed journey assertion rather than a crash or setup
error, reverts the patch even on interruption and prints patch -> first message.
"""

import re
import signal
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TEST_PATHS = ("scripts/", "docs/", ".justfile", "AGENTS.md")
# Journey checks fail as assertions or as deadline timeouts noted with the expected event.
ASSERTION = re.compile(r"^(?:AssertionError: (.+)|(Expected .+))$")
FAILED = re.compile(r"^(\S+) (\S+(?: \S+)*) FAILED \(")
LOG = re.compile(r"full output (.+?\.log)")
CRASH = re.compile(r"panicked at .+")


def git(*args, check=True):
    return subprocess.run(["git", *args], cwd=REPO, check=check, capture_output=True, text=True)


def patch_paths(patch):
    rows = git("apply", "--numstat", str(patch)).stdout.splitlines()

    return [row.split("\t", 2)[2] for row in rows]


def message_in(lines):
    """The journey check message in failure output, preferring assertions over notes."""
    message = None

    for line in lines:
        if found := ASSERTION.match(line):
            message = found[1] or message or found[2][:200]

    return message


def failures(output):
    """(renderer case, check message or None) for each failed run in `output`."""
    pending, runs = [], []

    for line in output.splitlines():
        if found := FAILED.match(line):
            # The printed excerpt can omit the cause; the full log keeps it.
            log = LOG.search(line)
            full = Path(log[1]).read_text(errors="replace").splitlines() if log else []
            runs.append((f"{found[1]} {found[2]}", message_in(pending) or message_in(full)))
            pending = []
        else:
            pending.append(line)

    return runs


def check(patch, cases):
    """Apply `patch`, run `cases`, revert; return (verdict, message, seconds)."""
    if touched := [path for path in patch_paths(patch) if path.startswith(TEST_PATHS)]:
        return "rejected", f"patch edits test or doc paths {touched}", 0.0

    git("apply", str(patch))
    started = time.monotonic()

    try:
        result = subprocess.run(
            ["just", "journey", *cases],
            cwd=REPO,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
    finally:
        git("apply", "-R", str(patch))

    elapsed = time.monotonic() - started
    output = result.stdout
    runs = failures(output)

    if result.returncode == 0:
        return "passed", "journey passed with the patch applied", elapsed

    if crash := CRASH.search(output):
        return "crash", crash[0], elapsed

    if not runs:
        tail = output.strip().splitlines()[-1:] or ["no output"]
        return "setup", f"build or setup failed: {tail[0]}", elapsed

    for run, message in runs:
        if message is None:
            return "crash", f"{run} failed without an assertion", elapsed

    return "failed", "; ".join(f"{run}: {message}" for run, message in runs), elapsed


def interrupt(*_):
    raise KeyboardInterrupt


def main(argv):
    if "--" not in argv:
        sys.exit("usage: just break-check <case...> -- <patch>...")

    split = argv.index("--")
    cases, patches = argv[:split], [Path(patch).resolve() for patch in argv[split + 1 :]]

    if not cases or not patches:
        sys.exit("usage: just break-check <case...> -- <patch>...")

    for patch in patches:
        if git("apply", "--check", str(patch), check=False).returncode:
            sys.exit(f"{patch} does not apply cleanly")

    signal.signal(signal.SIGTERM, interrupt)
    started = time.monotonic()
    rows = []

    for patch in patches:
        print(f"break-check: {patch.name} on {' '.join(cases)}", flush=True)
        rows.append((patch.name, *check(patch, cases)))

    print(f"\n{'patch':30} {'verdict':9} {'time':>7}  first assertion")

    for name, verdict, message, elapsed in rows:
        print(f"{name:30} {verdict:9} {elapsed:6.1f}s  {message}")

    print(f"break-check: {len(rows)} patches in {time.monotonic() - started:.1f} s")

    return int(any(verdict != "failed" for _, verdict, *_ in rows))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
