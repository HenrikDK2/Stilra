"""Profiler-free wm probes shared by bench-idle and owner-idle.

`/proc/<pid>/stat` (utime, stime, minor faults), per-thread `status` (context switches; the
leader's voluntary switches count main-loop turns, since each blocking `epoll_wait` that
sleeps is one switch), `smaps_rollup` and per-class `smaps` PSS.
"""

import os
from pathlib import Path
import time

MIB = 1024 * 1024
TICKS = os.sysconf("SC_CLK_TCK")
# Fields after the closing ")" of /proc/<pid>/stat.
MINFLT, UTIME, STIME = 7, 11, 12
# Named mappings first; the remaining classes match by path.
CLASSES = (
    ("pixels", lambda name: name == "[anon:stilra:pixels]"),
    ("vk-host-import", lambda name: name == "[anon:stilra:vk-host-import]"),
    # Client SHM pools and the wm's own memfds; wm-bench clients also name theirs stilra:wm.
    ("memfd/shm", lambda name: name.startswith(("/memfd:", "/dev/shm/", "/SYSV"))),
    ("gpu", lambda name: name.startswith("/dev/dri") or "amdgpu" in name),
    ("heap/anon", lambda name: name in ("[heap]", "[anon]") or name.startswith("[anon:")),
    (
        "driver-libs",
        lambda name: any(key in name for key in ("vulkan", "mesa", "lvp", "LLVM", "radv")),
    ),
    ("files", lambda name: name.startswith("/")),
)


def fields(path):
    """Integer `key: value [unit]` lines of a procfs file."""
    values = {}

    for text in Path(path).read_text().splitlines():
        key, _, rest = text.partition(":")
        words = rest.split()

        if words and words[0].isdigit():
            values[key] = int(words[0])

    return values


def counters(pid):
    """Cumulative CPU seconds, faults and switches of `pid` at one instant."""
    stat = Path(f"/proc/{pid}/stat").read_text()
    words = stat[stat.rindex(")") + 2 :].split()
    switches = 0

    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            status = fields(task / "status")
        except (FileNotFoundError, ProcessLookupError):
            continue

        switches += status["voluntary_ctxt_switches"] + status["nonvoluntary_ctxt_switches"]

    leader = fields(f"/proc/{pid}/status")

    return dict(
        at=time.monotonic(),
        utime=int(words[UTIME]) / TICKS,
        stime=int(words[STIME]) / TICKS,
        minflt=int(words[MINFLT]),
        wakes=switches,
        turns=leader["voluntary_ctxt_switches"],
    )


def rates(before, after):
    """Per-window rates between two `counters` samples."""
    elapsed = after["at"] - before["at"]

    def delta(key):
        return after[key] - before[key]

    return dict(
        seconds=elapsed,
        utime=100 * delta("utime") / elapsed,
        stime=100 * delta("stime") / elapsed,
        cpu=100 * (delta("utime") + delta("stime")) / elapsed,
        minflt=delta("minflt"),
        faults_s=delta("minflt") / elapsed,
        wakes_s=delta("wakes") / elapsed,
        turns=delta("turns"),
        turns_s=delta("turns") / elapsed,
    )


def classes(pid):
    """PSS MiB per mapping class, plus RSS and total PSS."""
    totals = dict.fromkeys([name for name, _ in CLASSES] + ["other"], 0)
    name = None

    for text in Path(f"/proc/{pid}/smaps").read_text().splitlines():
        head, _, rest = text.partition(" ")

        if "-" in head and ":" not in head:
            parts = rest.split(None, 4)
            name = parts[4].removesuffix(" (deleted)") if len(parts) == 5 else "[anon]"
        elif head == "Pss:" and name is not None:
            kind = next((kind for kind, match in CLASSES if match(name)), "other")
            totals[kind] += int(rest.split()[0])

    status = fields(f"/proc/{pid}/status")
    rollup = fields(f"/proc/{pid}/smaps_rollup")
    result = {kind: kib / 1024 for kind, kib in totals.items()}

    if not naming_supported():
        # The wm's `stilra:*` anon labels never reach smaps; the classes would read 0.
        result["pixels"] = result["vk-host-import"] = None

    return dict(result, rss=status["VmRSS"] / 1024, pss=rollup["Pss"] / 1024)


def naming_supported():
    """True when this kernel keeps anon VMA names (CONFIG_ANON_VMA_NAME, Linux >= 5.17)."""
    import ctypes

    libc = ctypes.CDLL(None, use_errno=True)
    libc.mmap.restype = ctypes.c_void_p
    libc.mmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t] + [ctypes.c_int] * 3 + [ctypes.c_long]
    page = os.sysconf("SC_PAGE_SIZE")
    # PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS
    address = libc.mmap(None, page, 3, 0x22, -1, 0)

    if address in (None, ctypes.c_void_p(-1).value):
        return False

    # PR_SET_VMA, PR_SET_VMA_ANON_NAME
    label = ctypes.c_char_p(b"stilra:probe")
    named = libc.prctl(0x53564D41, 0, ctypes.c_ulong(address), ctypes.c_ulong(page), label) == 0
    libc.munmap(ctypes.c_void_p(address), ctypes.c_size_t(page))

    return named
