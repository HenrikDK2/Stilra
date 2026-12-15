#!/usr/bin/env python3
"""Measure and validate the session-only Nix store cache on an ephemeral CI runner."""

import argparse
import hashlib
import json
import os
import re
import selectors
import subprocess
import time
from pathlib import Path

OUTPUT = Path(os.environ.get("RUNNER_TEMP", ".target/tmp")) / "session-cache.json"
REFERENCE_BYTES = 262144
REFERENCE_SECONDS = 30


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def version(text):
    match = re.search(r"\d+\.\d+(?:\.\d+)?", text)
    if not match:
        raise ValueError(f"missing version: {text}")
    return tuple(map(int, match.group().split(".")))


def save(report):
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(json.dumps(report, indent=2) + "\n")


def prepare():
    installed = command("nix", "--version")
    if version(installed) < (2, 33):
        raise RuntimeError("session cache measurements require Nix 2.33 or newer")
    if version(command("sqlite3", "--version")) < (3, 37):
        raise RuntimeError("cache restoration requires SQLite 3.37 or newer")
    driver = command(
        "nix",
        "eval",
        "--raw",
        "--no-write-lock-file",
        ".#checks.x86_64-linux.session.driver.drvPath",
    )
    if not driver.startswith("/nix/store/") or not driver.endswith(".drv"):
        raise ValueError(f"invalid driver derivation: {driver}")
    branch = hashlib.sha256(os.environ["GITHUB_REF"].encode()).hexdigest()
    runtime = ".".join(map(str, version(installed)))
    prefix = f"nix-session-v1-{os.environ['RUNNER_OS']}-{os.environ['RUNNER_ARCH']}-{runtime}-{branch}-"
    key = prefix + Path(driver).name
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"prefix={prefix}\nkey={key}\n")
    print(f"session cache key: {key}")
    return {
        "schema_version": 1,
        "key": key,
        "prefix": prefix,
        "driver_derivation": driver,
        "nix": installed,
    }


def database():
    result = command(
        "sqlite3", "-readonly", "/nix/var/nix/db/db.sqlite", "PRAGMA integrity_check;"
    )
    if result != "ok":
        raise RuntimeError(f"Nix database integrity check failed: {result}")


def inventory(*paths):
    data = json.loads(
        command("nix", "path-info", "--json", "--json-format", "2", *paths)
    )["info"]
    if not isinstance(data, dict):
        raise TypeError("Nix path-info did not return a path map")
    return {
        path: {key: info[key] for key in ("narHash", "narSize", "references")}
        for path, info in data.items()
    }


def size(paths):
    return {
        "paths": len(paths),
        "nar_bytes": sum(info["narSize"] for info in paths.values()),
    }


def validate(report):
    report["reported_hit"] = os.environ.get("RESTORE_HIT", "")
    report["restored_key"] = os.environ.get("RESTORED_KEY", "")
    save(report)
    if report["reported_hit"] == "true" and not report["restored_key"]:
        raise RuntimeError("Nix cache was found but restoration did not complete")
    if report["restored_key"] and not report["restored_key"].startswith(
        report["prefix"]
    ):
        raise RuntimeError("Nix cache restoration returned an unexpected branch prefix")
    database()
    # The DB hash comparison detects corruption; producer trust remains the GitHub ref boundary.
    subprocess.run(["nix", "store", "verify", "--all", "--no-trust"], check=True)
    report["restored_store"] = size(inventory("--all"))
    print("session cache validated:", json.dumps(report["restored_store"]))


def retain(report):
    link = Path(os.environ["RUNNER_TEMP"]) / "stilra-session-driver"
    driver = str(link.resolve(strict=True))
    before = inventory("--recursive", driver)
    report["driver_output"] = driver
    report["driver_closure"] = before
    report["store_before_gc"] = size(inventory("--all"))
    settings = json.loads(command("nix", "config", "show", "--json"))
    report["retention_settings"] = {
        key: settings[key] for key in ["keep-derivations", "keep-outputs"]
    }
    save(report)
    subprocess.run(["nix", "store", "gc"], check=True)
    after = inventory("--recursive", driver)
    if after != before:
        raise RuntimeError("session driver closure changed during garbage collection")
    database()
    subprocess.run(
        ["nix", "store", "verify", "--recursive", "--no-trust", driver], check=True
    )
    report["store_after_gc"] = size(inventory("--all"))
    print(
        "session cache retained:",
        json.dumps({"closure": size(after), "store": report["store_after_gc"]}),
    )


def reference_output(arguments, timeout, maximum):
    deadline = time.monotonic() + timeout
    streams = {"stdout": bytearray(), "stderr": bytearray()}
    record = {"status": "incomplete", "output_truncated": False}
    total = 0
    try:
        with subprocess.Popen(
            arguments,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as process:
            try:
                with selectors.DefaultSelector() as reader:
                    reader.register(process.stdout, selectors.EVENT_READ, "stdout")
                    reader.register(process.stderr, selectors.EVENT_READ, "stderr")
                    while reader.get_map() and not record["output_truncated"]:
                        remaining = deadline - time.monotonic()
                        if remaining <= 0:
                            raise subprocess.TimeoutExpired(arguments, timeout)
                        for key, _ in reader.select(remaining):
                            chunk = os.read(key.fd, min(65536, maximum - total + 1))
                            if not chunk:
                                reader.unregister(key.fileobj)
                                continue
                            retained = chunk[: maximum - total]
                            streams[key.data].extend(retained)
                            total += len(retained)
                            if len(chunk) != len(retained):
                                record.update(
                                    status="output-truncated", output_truncated=True
                                )
                                break
                if not record["output_truncated"]:
                    code = process.wait(timeout=max(0, deadline - time.monotonic()))
                    record["status"] = "complete" if code == 0 else "failed"
            finally:
                if process.poll() is None:
                    process.kill()
                record["exit_code"] = process.wait()
    except subprocess.TimeoutExpired:
        record["status"] = "timeout"
    except OSError as error:
        record["error"] = str(error)
    record.update(
        {name: data.decode(errors="replace") for name, data in streams.items()}
    )
    record["output_bytes"] = total
    return record


def references(report):
    """Collect bounded file fragments; incomplete diagnostics are not a proof."""
    targets = sorted(
        "/nix/store/" + Path(path).name
        for path in report["driver_closure"]
        if Path(path).name.split("-", 1)[-1].startswith("rust-minimal-")
    )
    started = time.monotonic()
    records = []
    remaining_bytes = REFERENCE_BYTES
    for target in targets:
        remaining = REFERENCE_SECONDS - (time.monotonic() - started)
        record = {"target": target, "status": "budget-exhausted"}
        if remaining > 0 and remaining_bytes > 0:
            args = [
                "nix",
                "why-depends",
                "--offline",
                "--all",
                "--precise",
                report["driver_output"],
                target,
            ]
            record.update(reference_output(args, remaining, remaining_bytes))
            remaining_bytes -= record["output_bytes"]
        records.append(record)
    complete = bool(records) and all(row["status"] == "complete" for row in records)
    report["runtime_reference_diagnostics"] = {
        "budget_seconds": REFERENCE_SECONDS,
        "output_limit_bytes": REFERENCE_BYTES,
        "output_bytes": REFERENCE_BYTES - remaining_bytes,
        "seconds": time.monotonic() - started,
        "records": records,
        "complete": complete,
    }
    if not complete:
        print("::warning::Session runtime-reference diagnostics are incomplete")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "phase", choices=["prepare", "validate", "retain", "references"]
    )
    phase = parser.parse_args().phase
    start = time.monotonic()
    if phase == "prepare":
        report = prepare()
    else:
        report = json.loads(OUTPUT.read_text())
        {"validate": validate, "retain": retain, "references": references}[phase](
            report
        )
    report.setdefault("seconds", {})[phase] = time.monotonic() - start
    save(report)


if __name__ == "__main__":
    main()
