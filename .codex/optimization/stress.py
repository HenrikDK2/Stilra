"""Run the standard workload in a clean specialist worktree and prepare evidence for the lead."""

import argparse
import fcntl
import hashlib
import json
import os
import shutil
import subprocess
import time
from pathlib import Path

from state import ROLES, ROOT, require, verify_reports

REPO = ROOT.parent.parent


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("role", choices=ROLES)
    parser.add_argument("cycle", type=int)
    args = parser.parse_args()
    os.chdir(REPO)
    shared = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    with (shared / "optimization.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        require(not git("status", "--porcelain"), "start with a clean worktree")
        sha = git("rev-parse", "HEAD")
        name = f"{args.role}-{sha[:12]}-{time.time_ns()}"
        output = Path(".target/stress") / name
        output.mkdir(parents=True)
        log = output / "run.log"
        with log.open("w") as stream:
            stream.write(f"{args.role} {sha} just bench-stress release\n")
            stream.flush()
            run = subprocess.run(
                [str(ROOT / "cloud-nix"), "just", "bench-stress", "--out", str(output)],
                env={**os.environ, "STILRA_BENCH_PROFILE": "release"},
                stdout=stream,
                stderr=subprocess.STDOUT,
                check=False,
            )
        print(log)
        require(
            run.returncode == 0,
            "stress failed, preserve log and checkpoint the blocker",
        )
        require(
            git("rev-parse", "HEAD") == sha and not git("status", "--porcelain"),
            "worktree changed during measurement",
        )
        (mixed,) = output.glob("*/stress.md")
        folder = ROOT / f"cycle-{args.cycle}" / name
        folder.mkdir(parents=True)
        reports = {}
        for path in (
            log,
            mixed,
            mixed.with_name("report.md"),
            output / "desktop.md",
            output / "firefox-focus.md",
        ):
            target = folder / path.name
            shutil.copyfile(path, target)
            reports[path.name] = hashlib.sha256(target.read_bytes()).hexdigest()
        event = {
            "action": "stress",
            "role": args.role,
            "cycle": args.cycle,
            "command": "just bench-stress",
            "profile": "release",
            "sha": sha,
            "run": str(folder.relative_to(ROOT)),
            "status": run.returncode,
            "note": f"Full release stress test in {name}",
            "reports": reports,
        }
        verify_reports(event)
        (folder / "event.json").write_text(json.dumps(event, sort_keys=True) + "\n")
        print(folder / "event.json")


if __name__ == "__main__":
    main()
