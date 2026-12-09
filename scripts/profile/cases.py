"""Defect cases for the diagnosis corpus: builder plus the diagnosis it must produce."""

from corpus import MS, PID, T0, Trace


def firefox_shm_focus_switch():
    # The owner's capture: fast focus switching, Firefox SHM ingest on the main thread.
    t = Trace(6)
    t.frames_at(120, 0, 4.5e9)
    t.keys(6, 0, 4.5e9)
    t.commits(49, 66, int(1.77 * MS), 0, 4.5e9, size=(2560, 1440), damage=0.4)
    t.commits(46, 20, 100_000, 0, 4.5e9, pid=5600)
    t.frame_rows(120, surface=49, app="firefox", pid=5490, same=False)

    return t


def full_upload():
    t = Trace(6)
    t.frames_at(60)
    t.commits(7, 60, 300_000, damage=1.0, size=(3200, 2400), pid=6000)

    for i in range(360):
        t.span("surface-full-upload", int(i * 1e9 / 60) + 400_000, 1_500_000, (7,))

    return t


def commit_storm():
    t = Trace(6)
    t.frames_at(60)
    t.commits(12, 600, 50_000, size=(800, 600), pid=6100)

    return t


def idle_wakeups():
    t = Trace(8)

    for i in range(160):
        t.wake(int(i * 1e9 / 20), 100_000, token=14)

    return t


def frame_callbacks():
    t = Trace(6)
    t.frames_at(120)

    for i in range(2400):
        t.span("frame-callbacks", int(i * 1e9 / 400) + 600_000, 50_000)

    return t


def duplicate_copy():
    t = Trace(4)
    t.frames_at(30)
    t.commits(3, 2, 50_000, size=(5120, 1440), pid=6200)
    t.memory("Surface pixel copy", 3, 28 << 20)
    t.memory("Surface Vulkan texture", 3, 30 << 20)
    t.events.append(
        {
            "name": "memory:Sample",
            "ph": "C",
            "ts": T0_US,
            "pid": 1000,
            "tid": 0,
            "args": {"value": 0},
        }
    )

    return t


T0_US = 10_000_000


def memory_growth():
    t = Trace(20)
    t.frames_at(30)
    t.grow("firefox", 2000, 200, 420)

    return t


def memory_growth_profiler():
    # The wm's PSS rises 40 MiB, all of it profiler ring pages: recording cost, not a leak.
    t = Trace(20)
    t.frames_at(30)
    t.grow("wm", PID, 100, 140)

    for sample in t.samples:
        sample["processes"][0]["utime"] = 0

    t.memory("Profiler rings resident", 0, 0)
    t.memory("Profiler rings resident", 0, 40 * 2**20, at=20 * 10**9)

    return t


def overdraw():
    t = Trace(6)
    t.frames_at(120)

    for i in range(720):
        at = int(i * 1e9 / 120)
        t.mark("frame-paint-area", at, (i, 14_700_000, 500_000, 1))

    return t


def compose_blur():
    t = Trace(6)
    t.frames_at(100, compose=2_000_000, nest={"blur": 0.8})

    return t


def profiler_overhead():
    t = Trace(6)
    t.frames_at(30)
    t.overwritten = 50_000
    t.collector_cpu = 3.0

    return t


def fence_wait_only():
    # A long async fence wait is not CPU: nothing may be blamed for it.
    t = Trace(6)
    t.frames_at(100, compose=200_000)

    for i in range(600):
        t.span("fence", int(i * 1e7) + 400_000, 5 * MS)

    return t


def no_change_frames():
    t = Trace(6)
    t.frames_at(60)
    t.commits(5, 1, 60_000, size=(1200, 800), damage=0.02, pid=6300)
    t.frame_rows(60, same=True)

    return t


def clean_typing():
    t = Trace(6)
    t.keys(8, 0, 6e9, surfaces=(5,))
    t.frames_at(8)
    t.commits(5, 8, 60_000, size=(1200, 800), damage=0.02, pid=6300)

    return t


def process_cpu_split():
    # Rolling-dump resource history: Firefox busy, wm and panel light.
    t = Trace(10)
    t.frames_at(60)

    for tick in range(41):
        row = lambda name, pid, percent: {
            "pid": pid,
            "started": 9,
            "name": name,
            "utime": int(percent * tick / 4),
            "stime": 0,
            "pss_kib": 1,
            "uss_kib": 1,
            "rss_kib": 1,
            "fds": 3,
            "threads": [],
            "gpu_engine_ns": {},
        }
        t.samples.append(
            {
                "mono_ns": T0 + tick * 250_000_000,
                "system": {"psi": {}, "cpu_freq_khz": None, "load": None},
                "processes": [row("firefox", 5490, 50), row("wm", 5400, 9), row("panel", 5500, 1)],
            }
        )

    return t


# name -> (builder, rule that must rank first, entry fragment, culprit surface or None)
CASES = {
    "shm-focus-switch": (
        firefox_shm_focus_switch,
        "main-thread-copy",
        "handlers/surface/shm.rs::copy_damage",
        49,
        {"episode": "focus switching (keyboard)", "app_id": "firefox", "pid": 5490},
    ),
    "full-upload": (full_upload, "full-upload", "render/gpu/damage.rs::upload_damage", 7),
    "commit-storm": (
        commit_storm,
        "commit-storm",
        "handlers/surface/subsurface_commit.rs::commit",
        12,
    ),
    "idle-wakeups": (idle_wakeups, "idle-wakeups", "render/night_light.rs", None),
    "frame-callback-rate": (
        frame_callbacks,
        "frame-callback-rate",
        "state/frame_callbacks.rs::callbacks",
        None,
    ),
    "duplicate-copy": (
        duplicate_copy,
        "duplicate-copy",
        "render/gpu/damage.rs::upload_damage",
        None,
    ),
    "memory-growth": (memory_growth, "memory-growth", None, None),
    "memory-growth-profiler": (memory_growth_profiler, None, None, None),
    "process-cpu-split": (process_cpu_split, "process-cpu", None, None),
    "overdraw": (overdraw, "overdraw", "render/gpu/mod.rs::merge_dirty", None),
    "compose-blur": (compose_blur, "compose-cost", "render/gpu/compose.rs::draw_scene", None),
    "profiler-overhead": (profiler_overhead, "profiler-overhead", None, None),
    "no-change-frames": (no_change_frames, "no-change-frames", "backend/kms/pacing.rs", None),
    "fence-wait": (fence_wait_only, None, None, None),
    "clean-typing": (clean_typing, None, None, None),
}
