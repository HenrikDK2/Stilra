#!/usr/bin/env python3
"""Save and restore the session Nix store through an uncompressed file:// binary cache.

actions/cache then packs a few large NAR files (compressed with multithreaded zstd) instead
of one sudo tar of every store file. Only paths added since `baseline` travel. Every
failure is reported as a warning: a missing or broken cache only costs a rebuild.

baseline: record the store paths present before any restore.
restore DIR: import the paths in DIR; keep going when the import fails.
save DIR: export paths added since baseline into DIR.
"""

import os
import subprocess
import sys
import time
from pathlib import Path

LIST = Path(os.environ.get("RUNNER_TEMP", ".target/tmp")) / "session-store-baseline.txt"
CACHE_URI = "file://{}?compression=none&write-nar-listing=0"


def paths():
    out = subprocess.run(
        ["nix", "path-info", "--all"], check=True, text=True, capture_output=True
    ).stdout
    return set(out.split())


def nix_copy(direction, directory, names, sudo):
    prefix = ["sudo", "-E", "env", f"PATH={os.environ['PATH']}"] if sudo else []
    uri = CACHE_URI.format(directory)
    args = ["nix", "copy", "--no-check-sigs", direction, uri, *names]
    return subprocess.run(prefix + args, check=False).returncode == 0


def baseline():
    LIST.parent.mkdir(parents=True, exist_ok=True)
    LIST.write_text("\n".join(sorted(paths())) + "\n")
    print(f"baseline: {len(paths())} store paths", flush=True)


def restore(directory):
    started = time.monotonic()
    if not (Path(directory) / "nix-cache-info").exists():
        print("session store: nothing to import", flush=True)
        return
    names = ["--all"]
    ok = nix_copy("--from", directory, names, sudo=False) or nix_copy(
        "--from", directory, names, sudo=True
    )
    if not ok:
        print("::warning::Session store import failed; rebuilding", flush=True)
    print(f"session store imported in {time.monotonic() - started:.0f}s", flush=True)


def save(directory):
    started = time.monotonic()
    known = set(LIST.read_text().split()) if LIST.exists() else set()
    names = sorted(paths() - known)
    Path(directory).mkdir(parents=True, exist_ok=True)
    if not names or not nix_copy("--to", directory, names, sudo=False):
        print("::warning::Session store export failed; nothing cached", flush=True)
        (Path(directory) / "nix-cache-info").unlink(missing_ok=True)
        return
    print(
        f"session store exported {len(names)} paths in {time.monotonic() - started:.0f}s",
        flush=True,
    )


def main():
    phase = sys.argv[1]
    if phase == "baseline":
        baseline()
    elif phase == "restore":
        restore(sys.argv[2])
    elif phase == "save":
        save(sys.argv[2])
    else:
        raise SystemExit(f"unknown phase {phase}")


if __name__ == "__main__":
    main()
