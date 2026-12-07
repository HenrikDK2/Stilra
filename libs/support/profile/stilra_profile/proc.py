"""Best-effort Linux process counters, keyed by PID and start tick."""

import os
from collections import defaultdict, deque
from pathlib import Path
import time

from .memory import mappings

PROC = Path("/proc")
POWERCAP = Path("/sys/devices/virtual/powercap")
TICKS = os.sysconf("SC_CLK_TCK")
STILRA = frozenset(
    "wm stilra-session panel files wallpaper wm-portal osd lock screenshot "
    "stilra-greeter stilra-polkit lookapp wm-calibrate".split()
)


def read(path):
    try:
        return path.read_text(errors="replace")
    except OSError:
        return ""


def entries(path):
    try:
        return list(path.iterdir())
    except OSError:
        return []


def counters(path):
    stat = read(path / "stat")
    end = stat.rfind(")")
    fields = stat[end + 2 :].split()

    if len(fields) < 22 or end == -1:
        return None

    return {
        "name": stat[stat.index("(") + 1 : end],
        "parent_pid": int(fields[1]),
        "minor_faults": int(fields[7]),
        "major_faults": int(fields[9]),
        "utime": int(fields[11]),
        "stime": int(fields[12]),
        "started": int(fields[19]),
        "last_cpu": int(fields[36]) if len(fields) > 36 else None,
        "scheduler_policy": int(fields[38]) if len(fields) > 38 else None,
    }


def fields(path):
    return dict(line.split(":", 1) for line in read(path).splitlines() if ":" in line)


def number(text):
    words = text.split(maxsplit=1) if text else []
    return int(words[0]) if words and words[0].isdigit() else None


def thread(path):
    stat = counters(path)

    if stat is None:
        return None

    sched = read(path / "schedstat").split()
    status = fields(path / "status")
    stat.update(
        tid=int(path.name),
        runqueue_ns=int(sched[1]) if len(sched) >= 2 else None,
        scheduled=int(sched[2]) if len(sched) >= 3 else None,
        voluntary=number(status.get("voluntary_ctxt_switches")),
        involuntary=number(status.get("nonvoluntary_ctxt_switches")),
    )

    latest = counters(path)

    return stat if latest and latest["started"] == stat["started"] else None


def gpu(fd_paths, process):
    engines = {}
    memory = {}

    for path in fd_paths:
        try:
            target = os.readlink(path)
        except OSError:
            continue

        if not target.startswith("/dev/dri/"):
            continue

        fd = fields(process / "fdinfo" / path.name)

        if "drm-client-id" not in fd:
            continue

        # A duplicated descriptor reports the same client counters.
        client = (
            fd.get("drm-pdev") or fd.get("drm-driver"),
            fd.get("drm-client-id"),
        )

        for key, value in fd.items():
            parts = value.split()

            if len(parts) != 2 or not parts[0].isdigit():
                continue

            counter, unit = int(parts[0]), parts[1]
            identity = "/".join(map(str, (*client, key)))

            if key.startswith("drm-engine-") and unit == "ns":
                engines[identity] = counter

            if key.startswith(("drm-total-", "drm-memory-", "drm-resident-")):
                multiplier = {"B": 1, "KiB": 1024, "MiB": 1024**2}.get(unit)

                if multiplier:
                    memory[identity] = counter * multiplier

    return engines, memory


def details(path, stat):
    threads = [result for entry in entries(path / "task") if (result := thread(entry))]
    memory = fields(path / "smaps_rollup")
    io = fields(path / "io")
    private = [number(memory.get(key)) for key in ("Private_Clean", "Private_Dirty")]
    fd_paths = entries(path / "fd")
    engines, gpu_memory = gpu(fd_paths, path)
    rss = number(memory.get("Rss"))

    if rss is None:
        rss = number(fields(path / "status").get("VmRSS"))

    return {
        **stat,
        "pid": int(path.name),
        "threads": threads,
        "io_bytes": {key: number(io.get(key)) for key in ("read_bytes", "write_bytes")},
        "pss_kib": number(memory.get("Pss")),
        "uss_kib": sum(private) if None not in private else None,
        "rss_kib": rss,
        "memory_rollup_kib": {
            key: number(memory.get(key))
            for key in ("Pss_Anon", "Pss_File", "Pss_Shmem", "Swap", "SwapPss")
        },
        "memory_mappings": mappings(path / "smaps"),
        "fds": len(fd_paths) if fd_paths else None,
        "gpu_engine_ns": engines,
        "gpu_memory_bytes": gpu_memory,
    }


def energy():
    domains = {}

    for path in POWERCAP.rglob("*:*"):
        value = number(read(path / "energy_uj"))

        if value is not None:
            domains[path.name] = {
                "name": read(path / "name").strip(),
                "energy_uj": value,
                "max_energy_range_uj": number(read(path / "max_energy_range_uj")),
            }

    return domains


def system():
    pressure = {}

    for resource in ("cpu", "memory", "io"):
        for line in read(PROC / "pressure" / resource).splitlines():
            kind, *stalls = line.split()
            pressure[f"{resource}_{kind}"] = {
                key: int(value) if key == "total" else float(value)
                for key, value in (pair.split("=") for pair in stalls)
            }

    load = read(PROC / "loadavg").split()[:3]
    clocks = Path("/sys/devices/system/cpu/cpufreq").glob("policy*/scaling_cur_freq")

    return {
        "psi": pressure,
        "cpu_freq_khz": {path.parent.name: freq for path in clocks if (freq := number(read(path)))},
        "load": list(map(float, load)),
        "energy_domains": energy(),
    }


class Sampler:
    """Keep process identities and session membership across samples."""

    def __init__(self, session, wm_pid):
        self.session = session
        self.marker = os.fsencode(f"WAYLAND_DISPLAY={session.display}")
        self.wm_pid = wm_pid
        self.members = {}
        self.tracked = set()
        self.collector_pid = os.getpid()
        self.sampled_pids = {str(wm_pid)}

    def matches(self, path, pid, started):
        if pid == self.wm_pid:
            return True

        cached = self.members.get(pid)

        if cached is not None and cached[0] == started:
            return cached[1]

        try:
            matches = self.marker in (path / "environ").read_bytes().split(b"\0")
        except OSError:
            matches = False

        self.members[pid] = started, matches

        return matches

    def sample(self):
        now = time.monotonic_ns()
        self.session.sample_memory()
        selected = set()
        candidates = {}
        children = defaultdict(list)
        endpoints = self.session.components()
        wm = counters(PROC / str(self.wm_pid))
        launcher_pid = wm["parent_pid"] if wm else None

        for path in entries(PROC):
            if not path.name.isdecimal():
                continue

            try:
                if path.stat().st_uid != os.getuid():
                    continue
            except OSError:
                continue

            stat = counters(path)

            if stat is None:
                continue

            pid = int(path.name)

            if pid == self.collector_pid:
                continue

            candidates[pid] = path, stat
            children[stat["parent_pid"]].append(pid)
            name = stat["name"]
            launcher = pid == launcher_pid and name == "stilra-session"

            if (
                launcher
                or pid in endpoints
                or (pid, stat["started"]) in self.tracked
                or self.matches(path, pid, stat["started"])
            ):
                selected.add(pid)

        self.members = {pid: data for pid, data in self.members.items() if pid in candidates}
        queue = deque(sorted(selected))
        processes = []

        # A worker launched by a session process need not inherit WAYLAND_DISPLAY.
        while queue:
            pid = queue.popleft()
            path, stat = candidates[pid]
            row = details(path, stat)
            latest = counters(path)

            if latest is None or latest["started"] != stat["started"]:
                continue

            processes.append(row)

            if pid == self.wm_pid or pid in endpoints or stat["name"] in STILRA:
                self.sampled_pids.add(path.name)

            for child in children[pid]:
                if child not in selected and candidates[child][1]["started"] >= stat["started"]:
                    selected.add(child)
                    queue.append(child)

        self.tracked = {(row["pid"], row["started"]) for row in processes}

        return {
            "mono_ns": now,
            "system": system(),
            "processes": processes,
        }
