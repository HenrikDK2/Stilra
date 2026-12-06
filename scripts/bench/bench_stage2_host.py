"""Hold the host CPU slot and publish the sandboxed Stage 2 report."""

import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

from bench_build import git_revision
from bench_deadline import claim_timed
from bench_report import write_report
from bench_slot import ACTIVE


def claim_stage2():
    os.sched_setaffinity(0, os.sched_getaffinity(0) - {0, 8})

    if not os.environ.get(ACTIVE):
        claim_timed()

    if os.environ.get(ACTIVE) in (None, "none"):
        sys.exit("Stage 2 benchmarks require a pinned CPU slot")


def run_sandboxed(destination, entrypoint):
    # Keep the host slot lock alive while the isolated child inherits the pin.
    claim_stage2()
    target = Path(".target")
    target.mkdir(exist_ok=True)
    env = os.environ | {"WM_BENCH_REVISION": git_revision()}

    directory = Path(tempfile.mkdtemp(prefix="stage2-", dir=target))
    report = directory / "stage2.json"
    published = False

    try:
        status = sp.call(
            [
                "scripts/dev/sandbox",
                sys.executable,
                entrypoint,
                *sys.argv[1:],
                "--keep-checkpoint",
                "--output",
                report,
            ],
            env=env,
        )

        if not status:
            write_report(destination, json.loads(report.read_text()))
            published = True

        return status
    finally:
        checkpoints = list(directory.glob("*.partial.jsonl"))

        if published or not checkpoints:
            shutil.rmtree(directory)
        else:
            for checkpoint in checkpoints:
                print(f"Stage 2 checkpoint retained at {checkpoint}", file=sys.stderr)
