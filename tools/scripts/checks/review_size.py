"""Measure the staged review and preview its optional development log trailers."""

import argparse
import json
import subprocess
from pathlib import Path, PurePosixPath


def git(*args, message=None):
    return subprocess.check_output(["git", *args], input=message)


def measure(numstat):
    groups = {
        key: {"paths": 0, "added": 0, "deleted": 0}
        for key in ("all", "production", "tests")
    }
    components = set()
    for record in numstat.rstrip(b"\0").split(b"\0"):
        if not record.endswith(b".rs"):
            continue
        added, deleted, raw = record.split(b"\t", 2)
        path = PurePosixPath(raw.decode("utf-8", "surrogateescape"))
        if b"-" in (added, deleted):
            raise ValueError(
                f"Git reports binary Rust input, cannot count lines for {raw!r}"
            )
        if len(path.parts) >= 3 and path.parts[0] == "packages":
            components.add(path.parts[1])
        test = (
            "tests" in path.parts
            or path.name == "tests.rs"
            or path.name.endswith("_tests.rs")
        )
        for group in (groups["all"], groups["tests" if test else "production"]):
            group["paths"] += 1
            group["added"] += int(added)
            group["deleted"] += int(deleted)
    return {
        "package_components": sorted(components),
        "component_count": len(components),
        "rust": groups,
    }


def preview(reference, proposed=None):
    base = (
        git("rev-parse", "--verify", "--end-of-options", reference + "^{commit}")
        .decode()
        .strip()
    )
    if git("merge-base", "HEAD", base).decode().strip() != base:
        raise ValueError(f"{reference} must be an ancestor of HEAD")
    stats = git(
        "diff",
        "--cached",
        "--numstat",
        "-z",
        "--no-ext-diff",
        "--no-renames",
        base,
        "--",
    )
    rows = git(
        "log",
        "--reverse",
        "--format=%(trailers:key=Development-Log,valueonly,unfold)",
        base + "..HEAD",
        "--",
    )
    entries = [line for line in rows.decode().splitlines() if line.strip()]
    if proposed is not None:
        trailers = git("interpret-trailers", "--parse", message=proposed)
        for line in trailers.decode().splitlines():
            key, _, value = line.partition(":")
            if key.lower() == "development-log" and value.strip():
                entries.append(value.strip())
    return {"base": base, **measure(stats), "log_preview": entries}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--base", default="HEAD", help="ancestor to compare with the index"
    )
    parser.add_argument("--message-file", type=Path, help="proposed commit message")
    args = parser.parse_args()
    try:
        proposed = args.message_file.read_bytes() if args.message_file else None
        print(json.dumps(preview(args.base, proposed), indent=2))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
