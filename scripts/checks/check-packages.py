"""Check workspace packages separately to catch missing Cargo features."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
from time import monotonic


def package_names():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"]
    )
    workspace = json.loads(metadata)
    root = Path(workspace["workspace_root"])

    return sorted(
        package["name"]
        for package in workspace["packages"]
        if Path(package["manifest_path"]).relative_to(root).parts[0] == "libs"
        or any("bin" in target["kind"] for target in package["targets"])
    )


def check_package(name, jobs):
    # Cargo serializes writes to the shared target directory. Give the active
    # invocation all available jobs so waiting checks still reuse its artifacts.
    result = subprocess.run(
        ["cargo", "check", "--locked", "--quiet", "-p", name, "--jobs", str(jobs)],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )

    return name, result


def main():
    start = monotonic()
    packages = package_names()

    if "--scoped" in sys.argv[1:]:
        from scope import affected_set

        affected = affected_set()

        if affected is not None:
            packages = [name for name in packages if name in affected]
            print(f"Package checks scoped to {len(packages)} affected crates")

    jobs = len(os.sched_getaffinity(0))
    failures = 0

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        for name, result in pool.map(check_package, packages, [jobs] * len(packages)):
            if result.stdout:
                print(f"{name}:\n{result.stdout}", end="", flush=True)

            if result.returncode:
                failures += 1
                print(f"{name}: cargo check failed ({result.returncode})", flush=True)

    elapsed = monotonic() - start
    print(f"Package checks: {len(packages) - failures}/{len(packages)} passed in {elapsed:.2f}s")

    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
