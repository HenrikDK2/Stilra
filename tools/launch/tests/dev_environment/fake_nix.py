#!/usr/bin/env python3
"""Count Nix boundary calls and supply controlled shell environments; no Nix or network."""

import fcntl
import json
import os
import shlex
import signal
import subprocess
import sys
import time
from contextlib import suppress
from pathlib import Path

root = Path(os.environ["DEV_TEST_ROOT"])
action = "prep" if Path(sys.argv[0]).name == "prep" else sys.argv[1]
mode = os.environ.get("DEV_TEST_MODE", "normal")
if mode == "ignore-term" or (mode == "prep-ignore-term" and action == "prep"):
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
lock_inherited = False
if Path("/proc/self/fd").is_dir():
    for descriptor in Path("/proc/self/fd").iterdir():
        with suppress(FileNotFoundError):
            lock_inherited |= os.readlink(descriptor) == str(
                root / ".target/dev-env/.environment.lock"
            )
with (root / "calls.jsonl").open("a+") as stream:
    fcntl.flock(stream, fcntl.LOCK_EX)
    stream.seek(0)
    calls = [json.loads(line) for line in stream if line.strip()]
    count = sum(item["action"] == action for item in calls) + 1
    stream.write(
        json.dumps(
            {
                "action": action,
                "cwd": os.getcwd(),
                "args": sys.argv[1:],
                "lock_inherited": lock_inherited,
            }
        )
        + "\n"
    )
    stream.flush()

if action == "prep":
    # This is the preparation lock, distinct from the wrapper's environment lock.
    with (root / ".target/dev-env/.cloud-nix-prep.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
    if mode == "prep-ignore-term":
        time.sleep(5)
    sys.exit(7 if mode == "prep-fails" else 0)
if action == "develop":
    sys.exit(
        subprocess.run(sys.argv[sys.argv.index("-c") + 1 :], check=False).returncode
    )
if action != "print-dev-env":
    raise SystemExit(f"unexpected fixture invocation: {sys.argv}")

failed = mode in {"network-always", "prep-fails", "other-failure", "prep-ignore-term"}
failed = failed or (mode == "network-once" and count == 1)
if failed:
    print("export DEV_TEST_PREPARED=partial")
    print(
        "evaluation fixture failed"
        if mode == "other-failure"
        else "unable to download fixture input",
        file=sys.stderr,
    )
    sys.exit(1)
if mode in {"delay", "hold", "ignore-term"}:
    time.sleep(0.20 if mode == "delay" else 5)

profile = Path(sys.argv[sys.argv.index("--profile") + 1])
if mode != "missing-profile":
    profile.parent.mkdir(parents=True, exist_ok=True)
    profile.write_text("fixture GC root\n")
if mode != "empty-success":
    print(f"export DEV_TEST_PREPARED=ready-{count}")
    if path := os.environ.get("DEV_TEST_SHELL_PATH"):
        print("export PATH=" + shlex.quote(path))
    if top := os.environ.get("DEV_TEST_BUILD_TOP"):
        print("export NIX_BUILD_TOP=" + shlex.quote(top))
