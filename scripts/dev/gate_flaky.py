"""Load-flake recovery for the gate's journey stage.

A tier-2 case that failed in the parallel run is re-run alone once. Passing alone = FLAKY
(named in the summary, the handoff and the squash body); failing alone = FAILED. The stage log
gets one `FLAKY case ...` line per recovered case. Tier-1 cases get the same treatment from
nextest's `--retries 1` (see test-crates.py).
"""

import os
import re
import subprocess

RERUN = ["just", "journey"]
MARK = "FLAKY"
FAILED = re.compile(r"^journey-boot: (\S+) FAILED\b")


def failed_cases(log):
    """Distinct failed case names in a journey stage log, in order."""
    lines = log.read_text(errors="replace").splitlines()

    return list(dict.fromkeys(m[1] for line in lines if (m := FAILED.match(line))))


def run_alone(case, logs, cpus, cwd):
    """One case alone on the journey slot; True when it passed."""
    command = os.environ.get("STILRA_GATE_RERUN", "").split() or RERUN
    command = [*command, case]

    if cpus:
        command = ["taskset", "-c", ",".join(map(str, cpus)), *command]

    with (logs / f"gate-rerun-{case}.log").open("wb") as out:
        done = subprocess.run(command, cwd=cwd, stdin=subprocess.DEVNULL, stdout=out, stderr=out)

    return done.returncode == 0


def recover(log, logs, cpus, cwd):
    """Re-run each failed case alone. Returns (all passed alone, flaky cases, still failing)."""
    cases = failed_cases(log)

    if not cases:
        return False, [], []

    flaky, failing = [], []

    for case in cases:
        (flaky if run_alone(case, logs, cpus, cwd) else failing).append(case)

    with log.open("a") as out:
        for case in flaky:
            out.write(f"{MARK} {case} (failed in the parallel run, passed alone)\n")

        for case in failing:
            out.write(f"{case} failed alone again: {logs / f'gate-rerun-{case}.log'}\n")

    return not failing, flaky, failing
