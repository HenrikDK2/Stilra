"""One bench-idle owner-desktop run: session, load, measured window, probes.

The wm runs at the owner's 5120x1440@120, scale 1.15, Vulkan (lavapipe), SDR or HDR.
Pacing scenarios (`idle_scenarios.PACED`) run the KMS draw path on the fake clock
(`--planes default --kms-fake clock`): vblank callback pacing, repaint deadlines and the
fake cursor plane. Compose scenarios run headless: on the fake KMS path lavapipe has no
modifier-capable scanout targets, the wm falls back to dumb buffers and composes every
frame on the CPU, which would hide the Vulkan-versus-CPU difference E1 and E6 measure.
A plain run reads only /proc (the gated numbers); a profiled run adds wakes by source,
copies and CPU frames from the trace, and is never gated.
"""

import os
from pathlib import Path
import shutil
import time

from flow_session import session
import idle_probe
import idle_profile
import idle_scenarios
import idle_syscalls

SIZE = "5120x1440"
REFRESH = "120"
SETTLE_SECONDS = 2
PROFILES = Path(os.environ.get("BENCH_IDLE_PROFILES", ".target/bench-idle"))


def session_args(name, mode):
    args = ["--size", idle_scenarios.SIZES.get(name, SIZE), "--renderer", "vulkan"]
    args += ["--refresh", REFRESH]

    if name in idle_scenarios.PACED:
        args += ["--planes", "default", "--kms-fake", "clock"]

    return args + (["--hdr", "on"] if mode == "hdr" else [])


def presents(trace_text, start, end):
    """Composed frames in [start, end) seconds from the `--trace` file (ns stamps)."""
    count = 0

    for text in trace_text.splitlines():
        stamp, _, rest = text.partition(" ")

        if rest.startswith("frame ") and start * 1e9 <= int(stamp) < end * 1e9:
            count += 1

    return count


def measure(name, mode, seconds, *, profiled=False, strace=False):
    env = {"WM_VK_RENDER_NODE": "0", "STILRA_PROFILE": None, "WM_PROFILE": None}
    directory = PROFILES / f"{name}-{mode}"

    if name == "callback-loop":
        # A real session arms the stall watchdog (two `setitimer` per loop turn, E4); the
        # headless wm only does with this variable, so the syscall gate sees the real cost.
        env["WM_TEST_STALL_WATCHDOG"] = "1"

    if profiled:
        shutil.rmtree(directory, ignore_errors=True)
        directory.mkdir(parents=True)
        env.update(WM_PROFILE=str(directory.resolve()), STILRA_PROFILE="1")

    with session(*session_args(name, mode), env=env, config=idle_scenarios.CONFIG) as current:
        load = idle_scenarios.start(name, current)
        time.sleep(SETTLE_SECONDS)
        pid = current.wm.pid
        summary = idle_syscalls.scratch(current.path)
        tracer = idle_syscalls.start(pid, summary) if strace else None
        before = idle_probe.counters(pid)
        load.run(seconds)
        after = idle_probe.counters(pid)
        memory = idle_probe.classes(pid)
        calls = idle_syscalls.stop(tracer, summary) if strace else {}
        report_error = finish(current)
        trace = (current.path / "trace").read_text()
        capture = current.capture.directory if current.capture else None

    row = idle_probe.rates(before, after)
    frames = presents(trace, before["at"], after["at"])
    commits = load.counts["commits"]
    cycles = load.counts["cycles"]
    row.update(
        memory,
        frames_s=frames / row["seconds"],
        turns_per_frame=row["turns"] / frames if frames else None,
        commits=commits,
        faults_per_commit=row["minflt"] / commits if commits else None,
        cycles_s=cycles / row["seconds"],
        turns_per_cycle=row["turns"] / cycles if cycles else None,
        cpu_per_cycle_us=1e4 * row["cpu"] / (cycles / row["seconds"]) if cycles else None,
        load=dict(load.counts),
    )

    if strace:
        row["syscalls_per_cycle"], row["syscalls_top"] = idle_syscalls.per_cycle(calls, cycles)

    if capture is not None:
        row["profile"] = idle_profile.evidence(capture, before["at"], after["at"])
        row["profile"]["report_error"] = report_error

    return row


def finish(current):
    """End the session; a profile report renderer failure is returned, not raised.

    The capture dumps `wm.trace.json` before rendering `report.md`, so the window evidence
    survives; the second `finish` skips the finished capture and exits the wm.
    """
    try:
        current.finish()
    except Exception as error:  # noqa: BLE001 - any renderer bug; the dump is already on disk
        if current.capture is None or not current.capture.finished.is_set():
            raise

        current.finish()

        return f"{type(error).__name__}: {error}"

    return None
