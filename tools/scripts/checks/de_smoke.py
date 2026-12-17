#!/usr/bin/env python3
"""Run the reviewed desktop smoke cases, checking their real journey catalog first."""

import argparse
import json
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path

CASES = (
    "osd_volume",
    "panel_notice_card",
    "notification_actions",
    "notification_actions_scale_2",
    "greeter_choices",
    "polkit_dialog",
    "keyring_prompt",
    "network_secrets",
    "seek_open",
    "picker_modes",
    "file_chooser_modes",
    "file_ops",
    "viewer_slide",
    "files_frost",
    "capture_editor",
    "task_manager_priority",
    "task_manager_performance",
)


def resolve(metadata, cases):
    # Source names narrow compilation. Only the compiled catalog authorizes a case.
    owners = {}
    for package in metadata["packages"]:
        for target in package["targets"]:
            if "test" not in target["kind"] or not target["name"].startswith(
                "journey_"
            ):
                continue
            text = Path(target["src_path"]).read_text()
            for name in re.findall(r"\bfn\s+(\w+)\s*\(", text):
                if name in cases:
                    if name in owners:
                        raise ValueError(f"ambiguous journey: {name}")
                    owners[name] = package["name"], target["name"]
    missing = set(cases) - owners.keys()
    if missing or len(set(cases)) != len(cases):
        raise ValueError(f"duplicate smoke IDs or missing journeys: {sorted(missing)}")
    return [(name, *owners[name]) for name in cases]


def authorized(catalog, name):
    matches = [meta for meta in catalog if meta["name"] == name]
    return len(matches) == 1 and matches[0]["full_suite_only"] is False


def passed(code, output):
    summary = "test result: ok. 1 passed; 0 failed; 0 ignored;"
    return (
        code == 0
        and not re.search(r"\b(?:skip|skipped|skipping)\b", output, re.IGNORECASE)
        and output.count(summary) == 1
    )


SKIPPED = []


def run(command, log):
    start = time.monotonic()
    with log.open("wb") as stream:
        result = subprocess.run(
            command, stdout=stream, stderr=subprocess.STDOUT, check=False
        )
    output = log.read_text(errors="replace")
    print(output, end="")
    print(f"{log.stem}: {time.monotonic() - start:.2f}s", flush=True)
    if "journey-skip: " in output:
        SKIPPED.append(log.stem)
    return passed(result.returncode, output)


def execute(plan, logs):
    logs.mkdir(parents=True, exist_ok=True)
    Path(".target").mkdir(exist_ok=True)
    driver = next(
        (Path(os.environ["WM_APPS_MESA"]) / "share/vulkan/icd.d").glob("lvp_icd*.json")
    )
    os.environ["JOURNEY_GPU"] = "cpu"
    base = [
        "tools/scripts/dev/sandbox",
        "env",
        f"VK_DRIVER_FILES={driver}",
        "CARGO_INCREMENTAL=0",
        f"CARGO_BUILD_JOBS={os.cpu_count() or 1}",
    ]
    subprocess.run(
        [
            *base,
            "cargo",
            "flow-build",
            "--locked",
            "-p",
            "stilra-image-viewer",
            "-p",
            "stilra-files",
        ],
        check=True,
    )
    catalogs = {}
    failed = []
    # One shared -p set gives every invocation the same feature unification, so
    # shared crates such as stilra-wm compile once per job, not once per package.
    selected = [
        flag for package in sorted({row[1] for row in plan}) for flag in ("-p", package)
    ]
    for case, package, target in plan:
        test = ["cargo", "flow-test", "--locked", *selected, "--test", target]
        flags = ["--", "--exact", "--nocapture", "--test-threads=1"]
        key = (package, target)
        if key not in catalogs:
            with tempfile.TemporaryDirectory(dir=Path.cwd() / ".target") as directory:
                path = Path(directory) / "catalog.jsonl"
                inside = Path("/workspace") / path.relative_to(Path.cwd())
                command = [
                    *base,
                    f"STILRA_JOURNEY_CATALOG={inside}",
                    *test,
                    "journey_catalog",
                    *flags,
                ]
                log = logs / f"{package}-{target}-catalog.log"
                ok = run(command, log)
                catalogs[key] = (
                    [json.loads(row) for row in path.read_text().splitlines()]
                    if ok
                    else []
                )
        if not authorized(catalogs[key], case):
            print(f"{case}: missing, duplicate, full-only or invalid catalog")
            failed.append(case)
        elif not run([*base, *test, case, *flags], logs / f"{case}.log"):
            failed.append(case)
    print(
        f"smoke: {len(plan) - len(failed)} passed, {len(SKIPPED)} skipped, {len(failed)} failed"
    )
    if failed:
        raise SystemExit(
            f"Failed desktop smoke cases: {', '.join(failed)}"
            + (f" (skipped, not passed: {', '.join(SKIPPED)})" if SKIPPED else "")
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--list", action="store_true", help="show source candidates without running"
    )
    parser.add_argument("--logs", type=Path, default=Path(".target/logs/de-smoke"))
    parser.add_argument(
        "--shard",
        default="1/1",
        help="run plan cases I, I+N, I+2N... as I/N (1-based); all N shards cover every case once",
    )
    args = parser.parse_args()
    index, count = (int(part) for part in args.shard.split("/"))
    if not 1 <= index <= count:
        raise SystemExit(f"invalid shard {args.shard}")
    metadata = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ]
    )
    plan = resolve(json.loads(metadata), CASES)
    for row in plan:
        print(*row)
    if not args.list:
        execute(plan[index - 1 :: count], args.logs)


if __name__ == "__main__":
    main()
