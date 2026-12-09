"""Verify the idle profile: CPU samples named to file:line, wakeups by source, profiler cost."""

import json
from pathlib import Path
import re
import time

import metrics
from visuals import deadline

IDLE_S = 30
# A true idle window burns almost nothing; allow the compositor's own bookkeeping.
IDLE_CPU_PERCENT = 2.0


def samples_between(cpu, begin_ns, end_ns):
    return [row for row in cpu["samples"] if begin_ns <= row[0] < end_ns]


def verify(desktop):
    profile = desktop.run
    directory = Path(profile("stilra-profile", "start", "--no-perf").decode().strip())
    desktop.step("hold the desktop idle for the profile window")
    idle_begin = time.monotonic_ns()
    time.sleep(IDLE_S)
    idle_end = time.monotonic_ns()

    desktop.step("burst of terminal repaints after the idle window")

    with deadline("terminal did not map"):
        with desktop.launch(["foot", "--maximized", "-a", "profile-idle"], b"profile-idle"):
            desktop.until_frame(lambda frame: frame.pixel(960, 540) is not None)

    profile("stilra-profile", "stop")

    desktop.step("trim the heap and read how much RSS was allocator retention")
    trim = profile("stilra-profile", "trim").decode().strip()
    found = re.match(r"rss ([\d.]+) -> ([\d.]+) MiB \(([-+][\d.]+)\), anon .*heap held/live", trim)
    assert found, trim
    # malloc_trim only gives pages back; 0.5 MiB covers the reply's own allocations.
    assert float(found[2]) <= float(found[1]) + 0.5, trim
    cpu = json.loads((directory / "wm.cpu.json").read_text())
    wakeups = json.loads((directory / "wm.wakeups.json").read_text())
    report = (directory / "report.md").read_text()
    data = json.loads((directory / "report.json").read_text())

    assert cpu["status"], cpu
    assert "## Idle budget" in report, report

    # The sampler either runs, or says why it cannot (perf_event_paranoid, seccomp, …).
    if cpu["status"].startswith("unavailable"):
        assert "perf_event_open" in cpu["status"] or "mmap" in cpu["status"], cpu["status"]
        metrics.record(cpu_sampler_unavailable=1)
    else:
        assert cpu["hz"] > 0 and cpu["maps"], cpu
        idle = samples_between(cpu, idle_begin, idle_end)
        percent = 100 * len(idle) / cpu["hz"] / IDLE_S
        assert percent < IDLE_CPU_PERCENT, f"{len(idle)} samples in a {IDLE_S} s idle window"
        # Every stack id points into the stack table, and the report names the top function.
        assert all(row[2] < len(cpu["stacks"]) for row in cpu["samples"] if row[2] >= 0), cpu
        mine = [row for row in data["idle_budget"]["cpu"] if row["pid"] == cpu["pid"]]
        assert mine, data["idle_budget"]["cpu"]

        if cpu["samples"]:
            assert mine[0]["top"] and mine[0]["top"][0]["function"], mine[0]

        if desktop.env.get("STILRA_PROFILE_SAMPLER") == "timer":
            assert cpu["status"].startswith("mode=timer"), cpu["status"]
            assert cpu["samples"], "timer sampler took no samples during the burst"
            per_thread = {}

            for row in cpu["samples"]:
                per_thread[row[1]] = per_thread.get(row[1], 0) + 1

            for tid, count in sorted(per_thread.items(), key=lambda item: -item[1]):
                name, user, system = cpu["threads"].get(str(tid), ["?", 0, 0])[:3]
                ticks = user + system
                line = f"timer samples {name} tid {tid}: {count} (cpu ticks {ticks})"
                print(line)

                root = Path(__file__).resolve().parents[2]

                with (root / ".target/journey-metrics/timer-threads.txt").open("a") as out:
                    out.write(line + "\n")

        metrics.record(idle_cpu_percent=percent, cpu_samples=len(cpu["samples"]))

    # Wakeups are counted per source; timers name the call site that armed them.
    assert wakeups["sources"], wakeups
    assert all(timer["file"] and timer["line"] for timer in wakeups["timers"]), wakeups["timers"]
    # Per-dispatch thread CPU and the no-work counter are reported for every handled source.
    handled = [source for source in wakeups["sources"] if source["dispatches"]]
    assert handled, wakeups["sources"]
    assert all(source["no_work_dispatches"] <= source["dispatches"] for source in handled)
    assert all(source["cpu_p50_ns"] <= source["cpu_max_ns"] for source in handled), handled
    assert "CPU per dispatch" in report, report

    own = wakeups["profiler"]["sampler"]
    cost = 100 * own["cpu_ns"] / own["elapsed_ns"]
    # Budget: the profiler adds < 0.05% CPU at idle (resource sampler; CPU drain is separate).
    assert cost < 0.05, f"resource sampler used {cost:.3f}% of a core"
    metrics.record(
        resource_sampler_cpu_percent=cost,
        drain_cpu_ms=cpu["drain_cpu_ns"] / 1e6,
        wakeup_sources=len(wakeups["sources"]),
        timer_sites=len(wakeups["timers"]),
    )
