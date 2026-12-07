"""Opt-in perf recording and offline callchain decoding."""

from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
from tempfile import TemporaryDirectory, TemporaryFile
import time

from .perf_symbols import resolve_split
from .proc import counters, entries


CPU_HZ = 997
CPU_EVENT = "software/cpu-clock/u"
EVENTS = {
    "cpu": (
        "perf.data",
        ["-e", CPU_EVENT, "-F", str(CPU_HZ), "--user-callchains", "--call-graph", "dwarf,8192"],
    ),
    "off_cpu": (
        "perf-offcpu.data",
        ["-e", "software/dummy/u", "--off-cpu", "--off-cpu-thresh", "0"],
    ),
}
HEADER = re.compile(r"^\s*(.*?)\s+(\d+)/\s*(\d+)\s+(\d+)\.(\d{9}):\s+(\d+)\s+(\S+):\s*$")
FRAME = re.compile(r"^\s+([0-9a-f]+)\s+(.+) \((.+)\)$")
DSO_OFFSET = re.compile(r"^(.+)\+0x([0-9a-f]+)$")
BUILD_ID = re.compile(r"^([0-9a-f]{16,128})\s+(/.*)$")
ELF_ID = re.compile(r"Build ID: ([0-9a-f]+)")
SYNTHETIC_OFFCPU_TIME = (2**32 - 1) << 32


def snapshot(pids):
    processes = {}

    for pid in pids:
        path = Path("/proc") / str(pid)

        if process := counters(path):
            threads = {}

            for task in entries(path / "task"):
                if thread := counters(task):
                    threads[task.name] = thread["started"]

            processes[str(pid)] = {
                "start": process["started"],
                "name": process["name"],
                "threads": threads,
            }

    return processes


class Perf:
    """Capture existing session members; record capability failures alongside the data."""

    def __init__(self, directory, pid, enabled):
        self.directory = directory
        self.pids = sorted({int(item) for item in ([pid] if isinstance(pid, (str, int)) else pid)})
        self.children = {}
        self.interrupted = False
        self.status = {}
        self.before = snapshot(self.pids) if enabled else {}
        executable = shutil.which("perf") if enabled else None
        self.start_ns = time.monotonic_ns()
        self.end_ns = None

        for source, (name, flags) in EVENTS.items():
            if not executable or not self.before:
                reason = "disabled" if not enabled else "perf missing or no target"
                self.status[source] = {"status": "unavailable", "reason": reason}
                continue

            path = directory / name

            try:
                with path.with_suffix(".stderr").open("w") as errors:
                    self.children[source] = subprocess.Popen(
                        [
                            executable,
                            "record",
                            "-N",
                            "--clockid",
                            "monotonic",
                            *flags,
                            "-p",
                            ",".join(self.before),
                            "-o",
                            path,
                        ],
                        stdout=subprocess.DEVNULL,
                        stderr=errors,
                        env=tool_env(),
                        start_new_session=True,
                    )
            except OSError as error:
                self.status[source] = {"status": "unavailable", "reason": str(error)}

    def interrupt(self):
        if self.interrupted:
            return

        self.interrupted = True
        self.end_ns = time.monotonic_ns()

        for child in self.children.values():
            child.send_signal(signal.SIGINT)

    def close(self):
        if (self.directory / "perf-status.json").exists() and not self.children:
            return

        self.interrupt()
        after = snapshot(self.pids) if self.before else {}

        for source, child in self.children.items():
            path = self.directory / EVENTS[source][0]

            try:
                status = child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                status = child.wait()

            stderr = path.with_suffix(".stderr")

            with stderr.open() as errors:
                diagnostic = errors.read(4096).strip()

            succeeded = status in (0, -signal.SIGINT, 128 + signal.SIGINT)
            available = succeeded and path.exists() and path.stat().st_size > 0
            self.status[source] = {
                "status": "partial" if available else "unavailable",
                "reason": (
                    "sampling and attach boundaries"
                    if available
                    else diagnostic or f"perf exit {status}"
                ),
                "start_ns": self.start_ns,
                "end_ns": self.end_ns,
            }

            if not available:
                path.unlink(missing_ok=True)

        self.children.clear()
        identity = {"before": self.before, "after": after, "sources": self.status}

        try:
            identity["boot_id"] = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
        except OSError:
            pass

        (self.directory / "perf-status.json").write_text(json.dumps(identity) + "\n")


def tool_env():
    return {**os.environ, "LC_ALL": "C", "DEBUGINFOD_URLS": "", "PERF_CONFIG": "/dev/null"}


def command(argv, output=subprocess.PIPE, *, input=None):
    try:
        return subprocess.run(
            argv,
            input=input,
            stdout=output,
            stderr=subprocess.PIPE,
            text=True,
            timeout=60,
            env=tool_env(),
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        return subprocess.CompletedProcess(argv, 1, "", str(error))


def elf_id(path):
    result = command(["readelf", "-n", path])
    match = ELF_ID.search(result.stdout)

    return match[1] if result.returncode == 0 and match else None


def checked_debug(build_id, roots):
    """Return a version-matched split object and report rejected candidates."""
    relative = Path(".build-id") / build_id[:2] / (build_id[2:] + ".debug")
    rejected = []

    for root in roots:
        candidate = root / relative

        if candidate.is_file():
            if elf_id(candidate) == build_id:
                return candidate.resolve(), rejected

            rejected.append(str(candidate))

    return None, rejected


def symbol_tree(executable, data, tree):
    result = command([executable, "buildid-list", "-i", data])
    roots = [
        Path(path) for path in os.environ.get("NIX_DEBUG_INFO_DIRS", "").split(os.pathsep) if path
    ] + [Path("/run/current-system/sw/lib/debug"), Path("/usr/lib/debug")]
    problems = []
    aliases = set()
    debug_files = {}

    for line in result.stdout.splitlines():
        if not (match := BUILD_ID.fullmatch(line)):
            continue

        build_id, filename = match.groups()
        original = Path(filename)

        if ".." in original.parts or not original.is_file() or elf_id(original) != build_id:
            problems.append(f"missing or mismatched mapped ELF: {filename} ({build_id})")
            continue

        debug, rejected = checked_debug(build_id, roots)
        problems.extend(f"mismatched split symbols: {candidate}" for candidate in rejected)
        mapped = tree / original.relative_to("/")
        mapped.parent.mkdir(parents=True, exist_ok=True)

        if not mapped.is_symlink():
            mapped.symlink_to(original)

        aliases.add(filename)

        if debug:
            debug_files[filename] = debug

    if result.returncode:
        problems.append(result.stderr.strip() or "perf buildid-list failed")

    return problems, aliases, debug_files


def samples(lines, aliases):
    """Decode leaf-first callchains into root-first frames, with sample time in ns."""
    sample = None

    for line in lines:
        if match := HEADER.fullmatch(line.rstrip()):
            if sample:
                yield sample

            name, pid, tid, seconds, nanos, period, event = match.groups()
            sample = {
                "name": name,
                "pid": int(pid),
                "tid": int(tid),
                "timestamp_ns": int(seconds) * 10**9 + int(nanos),
                "period_ns": int(period),
                "event": event,
                "leaf_first": [],
            }
        elif not line.strip() and sample:
            yield sample
            sample = None
        elif sample and (frame := FRAME.fullmatch(line.rstrip())):
            ip, function, dso = frame.groups()
            offset = None

            if mapped := DSO_OFFSET.fullmatch(dso):
                dso, offset = mapped[1], int(mapped[2], 16)

            resolved = dso in aliases and function not in ("[unknown]", ip)
            sample["leaf_first"].append(
                {
                    "ip": ip,
                    "function": function if resolved else "[unknown]",
                    "dso": dso,
                    "offset": offset,
                    "inline": False,
                }
            )

    if sample:
        yield sample


def decode(directory, source, status):
    data = directory / EVENTS[source][0]
    executable = shutil.which("perf")

    if status["status"] == "unavailable":
        return [], status

    if not executable or not data.is_file():
        reason = "perf decoder missing" if not executable else "perf data missing"
        return [], {**status, "status": "unavailable", "reason": reason}

    with ExitStack() as stack:
        tree = Path(stack.enter_context(TemporaryDirectory(prefix="stilra-symfs-")))
        output = stack.enter_context(TemporaryFile(mode="w+t"))
        problems, aliases, debug_files = symbol_tree(executable, data, tree)
        result = command(
            [
                executable,
                "--buildid-dir",
                str(tree / "cache"),
                "script",
                "-i",
                data,
                "--ns",
                "--no-inline",
                "--show-kernel-path",
                "--show-lost-events",
                "--symfs",
                tree,
                "-F",
                "comm,pid,tid,time,period,event,ip,sym,dso,dsoff",
            ],
            output,
        )

        if result.returncode:
            return [], {**status, "status": "unavailable", "reason": result.stderr.strip()}

        output.seek(0)
        dropped = 0

        def lines():
            nonlocal dropped

            for line in output:
                if "PERF_RECORD_LOST" in line:
                    dropped += 1

                yield line

        event = "offcpu-time" if source == "off_cpu" else CPU_EVENT
        rows = [sample for sample in samples(lines(), aliases) if sample["event"] == event]
        resolve_split(rows, debug_files, problems, command)
        return rows, {
            **status,
            "symbol_problems": problems,
            "lost_records": dropped,
            "loss": {"dropped": None, "overwritten": 0, "lane_exhausted": 0},
        }


def hot_functions(directory):
    """Read the legacy flat summary when rebuilding older recordings."""
    cached = directory / "perf-hot.txt"
    data = directory / "perf.data"

    if not cached.exists() and data.exists() and not (directory / "perf-status.json").exists():
        options = "report --stdio --no-children -g none --percent-limit 1 --sort dso,symbol"
        result = command(["perf", *options.split(), "-i", data])
        rows = [
            line.strip()
            for line in result.stdout.splitlines()
            if "%" in line and not line.startswith("#")
        ][:15]

        if result.returncode == 0 and rows:
            cached.write_text("\n".join(rows) + "\n")

    return cached.read_text().splitlines() if cached.exists() else []
