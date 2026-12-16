"""Failure-only VM session evidence; successful journal waits collect nothing."""

import argparse
import contextlib
import json
import pwd
import shlex
import subprocess
import time
from datetime import timedelta
from pathlib import Path

COMMAND_BYTES = 32768
EXCERPT_CHARS = 8192
MAX_PROCESSES = 4
MAX_THREADS = 16
MAX_CONNECTORS = 16


def diagnose(machine, collector):
    """Diagnostics must never replace a failed readiness check."""
    try:
        command = shlex.join(
            ["timeout", "--kill-after=2s", "20s", *collector, "--collect", "/tmp/shared/guest"]
        )
        status, output = machine.execute(command, timeout=timedelta(seconds=25))
        print(f"session diagnostics exit={status}; shared guest/session-diagnostics.json")
        print(output[:EXCERPT_CHARS])
    except Exception as error:
        with contextlib.suppress(Exception):
            print(f"session diagnostics unavailable ({type(error).__name__})")


def wait_for_event(machine, pattern, filters, reader, collector):
    wait = shlex.join(["timeout", "90s", reader, pattern, *filters])
    recent = shlex.join(["journalctl", "--boot", "--no-pager", "-n", "40", *filters])
    try:
        status, output = machine.execute(
            f"{wait} || {{ {recent}; exit 1; }}", timeout=timedelta(minutes=2)
        )
    except Exception:
        diagnose(machine, collector)
        raise
    if status != 0:
        diagnose(machine, collector)
        raise AssertionError(f"missing journal event {pattern}:\n{output}")


def read_field(path, limit):
    try:
        with path.open("rb") as source:
            data = source.read(limit + 1)
        return {"text": data[:limit].decode(errors="replace"), "truncated": len(data) > limit}
    except OSError as error:
        return {"error": error.strerror or type(error).__name__}


def process_state(proc_root=Path("/proc"), uid=None):
    if uid is None:
        uid = pwd.getpwnam("greeter").pw_uid
    processes = []
    for path in sorted(proc_root.iterdir()):
        if not path.name.isdecimal():
            continue
        try:
            if path.stat().st_uid != uid:
                continue
        except OSError:
            continue
        comm = read_field(path / "comm", 128)
        if comm.get("text", "").strip() not in ("stilra-wm", ".stilra-wm-wrap"):
            continue
        if len(processes) == MAX_PROCESSES:
            return {"processes": processes, "truncated": True}
        status = read_field(path / "status", 4096)
        fields = {}
        for line in status.get("text", "").splitlines():
            name, separator, value = line.partition(":")
            if separator and name in ("State", "Threads", "VmRSS"):
                fields[name] = value.strip()
        record = {"pid": int(path.name), "comm": comm, "status": fields, "threads": []}
        try:
            threads = sorted((path / "task").iterdir(), key=lambda item: int(item.name))
            record["threads_truncated"] = len(threads) > MAX_THREADS
            for thread in threads[:MAX_THREADS]:
                record["threads"].append(
                    {
                        "tid": int(thread.name),
                        "comm": read_field(thread / "comm", 128),
                        "wchan": read_field(thread / "wchan", 256),
                        "syscall": read_field(thread / "syscall", 2048),
                        "stack": read_field(thread / "stack", 8192),
                    }
                )
        except OSError as error:
            record["error"] = error.strerror or type(error).__name__
        processes.append(record)
    return {"processes": processes, "truncated": False}


def drm_state(root=Path("/sys/class/drm")):
    connectors = sorted(
        path for path in root.iterdir() if path.name.startswith("card") and "-" in path.name
    )
    return {
        "connectors": [
            {
                "name": path.name,
                "status": read_field(path / "status", 128),
                "enabled": read_field(path / "enabled", 128),
                "modes": read_field(path / "modes", 4096),
            }
            for path in connectors[:MAX_CONNECTORS]
        ],
        "truncated": len(connectors) > MAX_CONNECTORS,
    }


def run_command(arguments):
    pipeline = shlex.join(arguments) + f" 2>&1 | stdbuf -o0 head -c {COMMAND_BYTES}"
    command = ["timeout", "--kill-after=1s", "3s", "bash", "-o", "pipefail", "-c", pipeline]
    try:
        result = subprocess.run(
            command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=5, check=False
        )
        output = result.stdout
        return {
            "status": result.returncode,
            "text": output[:COMMAND_BYTES].decode(errors="replace"),
            "truncated": len(output) >= COMMAND_BYTES,
        }
    except subprocess.TimeoutExpired as error:
        return {
            "error": "collector command exceeded five seconds",
            "text": (error.stdout or b"")[:COMMAND_BYTES].decode(errors="replace"),
        }
    except OSError as error:
        return {"error": error.strerror or type(error).__name__}


def save(path, snapshot):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(snapshot, indent=2) + "\n")
    temporary.chmod(0o644)
    temporary.replace(path)


def collect(directory):
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "session-diagnostics.json"
    snapshot = {"schema_version": 1, "started_unix_ns": time.time_ns(), "complete": False}
    save(path, snapshot)
    for name, capture in (("processes", process_state), ("drm", drm_state)):
        try:
            snapshot[name] = capture()
        except Exception as error:
            snapshot[name] = {"error": type(error).__name__}
        save(path, snapshot)
    journal = ["journalctl", "--boot", "--no-pager", "-n", "80", "--output=short-monotonic"]
    commands = {
        "services": [
            "systemctl",
            "show",
            "greetd.service",
            "systemd-logind.service",
            "systemd-udevd.service",
            "--property=Id,ActiveState,SubState,MainPID,Result,ExecMainCode,ExecMainStatus",
        ],
        "system_journal": [
            *journal,
            "-u",
            "greetd.service",
            "-u",
            "systemd-logind.service",
            "-u",
            "systemd-udevd.service",
        ],
        "greeter_journal": [*journal, "SYSLOG_IDENTIFIER=stilra-greeter"],
        "kernel_journal": [*journal, "--dmesg"],
    }
    snapshot["commands"] = {}
    for name, arguments in commands.items():
        snapshot["commands"][name] = run_command(arguments)
        save(path, snapshot)
    snapshot["complete"] = True
    save(path, snapshot)
    print(f"Bounded excerpt; full evidence: {path}", flush=True)
    print(json.dumps(snapshot, indent=2)[:EXCERPT_CHARS], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--collect", type=Path, required=True)
    collect(parser.parse_args().collect)
