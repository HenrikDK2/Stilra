"""bench-idle `workspace-roundtrip`: memory before, while shown and after a workspace trip.

Owner observation (capture 20261209T181539): wm PSS grows ~100 -> ~200 MB after looking at
applications on another workspace once and stays there. Clients map while workspace 2 is
shown (wm-bench sets no app id, so no window rule can park them there), then workspace 1
returns. Plain passes sample /proc only; the profiled pass dumps the memory snapshot per
phase for the per-surface holders (the dump itself leaves a profiler snapshot resident, so
only the plain passes feed the gated PSS). Renderers: `vulkan` and `software`. The dmabuf
window needs udmabuf; without it the scenario runs with the two SHM windows only.
"""

import json
import subprocess as sp
import time

from flow_session import BIN, line, session
import idle_probe
import idle_profile
import idle_scenarios

PHASES = ("before", "shown", "after")
SETTLE_SECONDS = 2
SHOWN_SECONDS = 3
AFTER_SECONDS = 5
SIZE = "5120x1440"
RENDERERS = ("vulkan", "software")
SHM_ENV = {
    "WM_BENCH_SIZE": idle_scenarios.SHM_SIZE,
    "WM_BENCH_BUFFER_SCALE": "2",
    "WM_BENCH_DAMAGE": "full",
    "WM_BENCH_CONTENT": "video",
}


def clients(current):
    """Two scale-2 SHM windows and, where udmabuf exists, one dmabuf window."""
    started = []

    for _ in range(2):
        client = current.process(
            [BIN / "wm-bench", "surface", "step"], env=SHM_ENV, stdin=sp.PIPE, stdout=sp.PIPE
        )
        line(client.stdout, b"^shown")
        started.append(client)

    if idle_scenarios.udmabuf_available():
        env = {"WM_BENCH_SIZE": "1280x720", "WM_BENCH_BUFFER": "udmabuf"}
        client = current.process([BIN / "wm-bench", "surface", "still"], env=env, stdout=sp.PIPE)
        started.append(client)

    return started


def snapshot(current, directory, phase):
    """Dump the memory snapshot of `phase`: region PSS plus the per-surface gauge holders."""
    target = (directory / phase).resolve()
    target.mkdir(parents=True, exist_ok=True)
    current.capture.session.request(f"dump {target}")
    data = json.loads((target / "memory.snapshot.json").read_text())
    holders = [
        (row["name"], round(row["bytes"] / 2**20, 2))
        for row in data["categories"]
        if row["bytes"] and row["name"].startswith("memory:")
    ]

    return dict(idle_profile.regions(target), holders=holders)


def measure(renderer, *, directory=None):
    """Samples keyed `<metric>_<phase>`: wm PSS, `pixels` PSS and, if `directory`, snapshots."""
    args = ["--size", SIZE, "--renderer", renderer, "--refresh", "120"]
    env = {"WM_VK_RENDER_NODE": "0", "STILRA_PROFILE": None, "WM_PROFILE": None}

    if directory is not None:
        directory.mkdir(parents=True, exist_ok=True)
        env.update(WM_PROFILE=str(directory.resolve()), STILRA_PROFILE="1")

    row = {}

    with session(*args, env=env, config=idle_scenarios.CONFIG) as current:
        pid = current.wm.pid

        def sample(phase):
            memory = idle_probe.classes(pid)
            row[f"pss_{phase}"], row[f"pixels_{phase}"] = memory["pss"], memory["pixels"]

            if directory is not None:
                row[f"snapshot_{phase}"] = snapshot(current, directory, phase)

        time.sleep(SETTLE_SECONDS)
        sample("before")
        current.send("Super+2")
        held = clients(current)
        time.sleep(SHOWN_SECONDS)
        sample("shown")
        current.send("Super+1")
        time.sleep(AFTER_SECONDS)
        sample("after")
        del held
        current.finish()

    row["pss_shown_growth"] = row["pss_shown"] - row["pss_before"]
    row["pss_growth"] = row["pss_after"] - row["pss_before"]

    return row


def holder_sum(snapshot, word):
    """MiB of the gauge holders whose name contains `word` in one phase snapshot."""
    return sum(mib for name, mib in snapshot["holders"] if word in name)


MODES = RENDERERS


def run(renderer, runs, window, directory):
    """`runs` plain passes plus one profiled pass; the kernel drops anon VMA names here, so
    `pixels` and the holder sums of every pass come from the profiled region table."""
    plain = [measure(renderer) for _ in range(runs)]
    profiled = measure(renderer, directory=directory)

    for row in plain:
        for phase in PHASES:
            snap = profiled[f"snapshot_{phase}"]
            row[f"pixels_{phase}"] = snap["pixels"]
            row[f"parked_{phase}"] = holder_sum(snap, "parked unscaled")
            row[f"copies_{phase}"] = holder_sum(snap, "pixel copy")
            row[f"texture_{phase}"] = holder_sum(snap, "Surface Vulkan texture")

        # lavapipe keeps texture memory in the wm's own heap (VRAM on a real GPU), so the gated
        # growth excludes the textures' change; `pss_growth` stays as measured.
        texture_growth = row["texture_after"] - row["texture_before"]
        row["pss_growth_ex_texture"] = row["pss_growth"] - texture_growth

    return plain, profiled


def mean(rows, key):
    return sum(row[key] for row in rows) / len(rows)


def table(label, rows):
    """One line: wm PSS before / shown / after, growth, `pixels` PSS and parked pixels after."""
    pss = " | ".join(f"{mean(rows, f'pss_{phase}'):.1f}" for phase in PHASES)
    pixels = "/".join(f"{mean(rows, f'pixels_{phase}'):.1f}" for phase in PHASES)

    return (
        f"| {label} | {pss} | {mean(rows, 'pss_growth'):.1f} | {pixels} "
        f"| {mean(rows, 'parked_after'):.1f} | {mean(rows, 'texture_after'):.1f}"
        f" | {mean(rows, 'pss_growth_ex_texture'):.1f} |"
    )


def evidence(label, profiled):
    """Per-phase holders of the profiled pass; profiler-own rows are labelled, not growth."""
    lines = []

    for phase in PHASES:
        rows = profiled[f"snapshot_{phase}"]["holders"]
        own = sum(mib for name, mib in rows if "Profiler" in name and "reserved" not in name)
        held = ", ".join(
            f"{name.removeprefix('memory:')} {mib}"
            for name, mib in rows
            if "Profiler" not in name and "budget" not in name
        )
        lines.append(f"  {label} holders {phase}: {held}; profiler-own resident {own:.2f}")

    return lines


HEADER = (
    "| scenario | PSS before | shown | after 5 s | growth | pixels PSS b/s/a | parked after "
    "| texture after | growth ex texture |\n"
    "|---|---:|---:|---:|---:|---:|---:|---:|---:|"
)
