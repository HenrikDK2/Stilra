#!/usr/bin/env python3
"""Keep substitutable paths out of the session Nix store cache; restore them by substitution.

prune: after the driver closure is retained, delete closure paths signed by
cache.nixos.org (a record of them goes into the store) and remember them. repair:
substitute the recorded paths again, from the store record (after a cache restore)
or the runner-local list (after saving). Any failure of prune restores the full store
first, so the cache is saved whole and the job still passes.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

STORE = Path("/nix/store")
SIGNER = "cache.nixos.org-1:"
RECORD = "session-pruned-paths"
LOCAL = Path(os.environ.get("RUNNER_TEMP", ".target/tmp")) / "session-pruned.txt"


def run(*args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def realise(names):
    if names:
        run("nix-store", "--realise", *[str(STORE / name) for name in names])


def recorded():
    found = sorted(STORE.glob(f"*-{RECORD}"))
    return found[-1].read_text().split() if found else []


def closure(driver):
    out = run(
        "nix",
        "path-info",
        "--recursive",
        "--json",
        "--json-format",
        "2",
        driver,
        stdout=subprocess.PIPE,
    ).stdout
    return json.loads(out)["info"]


def prune():
    link = Path(os.environ["RUNNER_TEMP"]) / "stilra-session-driver"
    driver = str(link.resolve(strict=True))
    info = closure(driver)
    names = sorted(
        name
        for name, meta in info.items()
        if str(STORE / name) != driver
        and any(sig.startswith(SIGNER) for sig in meta.get("signatures", []))
    )
    LOCAL.write_text("\n".join(names) + "\n")
    done = False
    try:
        for stale in STORE.glob(f"*-{RECORD}"):
            run("nix", "store", "delete", "--ignore-liveness", str(stale))
        record = Path(os.environ["RUNNER_TEMP"]) / RECORD
        record.write_text("\n".join(names) + "\n")
        run("nix", "store", "add-file", "--name", RECORD, str(record))
        for start in range(0, len(names), 200):
            batch = [str(STORE / name) for name in names[start : start + 200]]
            run("nix", "store", "delete", "--ignore-liveness", *batch)
        done = True
    except subprocess.CalledProcessError as error:
        print(f"prune failed ({error}); restoring the full store", flush=True)
        realise(names)
    kept = len(names) if done else 0
    print(f"pruned {kept} of {len(info)} closure paths", flush=True)


def repair_after_save():
    realise(LOCAL.read_text().split() if LOCAL.exists() else [])
    link = Path(os.environ["RUNNER_TEMP"]) / "stilra-session-driver"
    run("nix", "path-info", "--recursive", str(link))


def repair_after_restore():
    names = recorded()
    print(f"restoring {len(names)} substitutable paths", flush=True)
    realise(names)


def main():
    phase = sys.argv[1]
    {
        "prune": prune,
        "after-save": repair_after_save,
        "after-restore": repair_after_restore,
    }[phase]()


if __name__ == "__main__":
    main()
