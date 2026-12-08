"""Keyboard-to-frame latency workloads for the focus and launch scenarios."""

from bisect import bisect_right
from collections import Counter
import os
import sys
from typing import NamedTuple

import bench_session
from bench_session import CLOCK, WARMUP, WORKERS, receive, session, stats

# Linux evdev key codes of the injected combos, as reported by the compositor trace.
KEY_ENTER = 28
KEY_LEFT = 105
KEY_RIGHT = 106

FOCUS_METRICS = ("dispatch", "send_frame", "key_frame")
LAUNCH_METRICS = ("dispatch", "send_frame", "key_spawn", "spawn_map", "map_frame")


class Trial(NamedTuple):
    """One injected combo: send time, cutoff (client reaction time) and outcome."""

    send_ns: int
    cutoff_ns: int
    key_code: int
    timed_out: bool


class TraceEvent(NamedTuple):
    """One compositor trace line."""

    stamp_ns: int
    name: str
    arg: str


class FocusStep(NamedTuple):
    """Combo to inject and the client event that ends the trial."""

    combo: str
    key_code: int
    target_client: object
    client_event: str


def parse_trace(trace_text):
    """Return (events, malformed line count) of a trace file."""
    events = []
    malformed = 0

    for line in trace_text.splitlines():
        try:
            # Newer events carry several words after the name; they stay in `arg`.
            stamp, name, arg = line.split(maxsplit=2)
            events.append(TraceEvent(int(stamp), name, arg))
        except ValueError:
            malformed += 1

    return events, malformed


def bucket_events(events, trials):
    """Assign events to the disjoint [send, cutoff) window they fall in, keeping file order."""
    starts = [trial.send_ns for trial in trials]
    buckets = [[] for _ in trials]

    for event in events:
        index = bisect_right(starts, event.stamp_ns) - 1

        if index >= 0 and event.stamp_ns < trials[index].cutoff_ns:
            buckets[index].append(event)

    return buckets


def find_event(events, name, after=-1, arg=None):
    """Index of the first matching event after index `after`; ValueError(name) if none."""
    for index in range(after + 1, len(events)):
        event = events[index]

        if event.name == name and (arg is None or event.arg == arg):
            return index

    raise ValueError(name)


def analyze(trace, trials, scenario):
    """Match within disjoint [send, cutoff) windows, preserving file order."""
    events, malformed = parse_trace(trace)
    buckets = bucket_events(events, trials)
    focus = scenario == "focus"
    metrics = {name: [] for name in (FOCUS_METRICS if focus else LAUNCH_METRICS)}
    failures = Counter()

    for trial, trial_events in zip(trials, buckets):
        if trial.timed_out:
            failures["timeout"] += 1
            continue

        pairs = zip(trial_events, trial_events[1:])

        if any(earlier.stamp_ns > later.stamp_ns for earlier, later in pairs):
            failures["out_of_order"] += 1
            continue

        try:
            record_trial_metrics(metrics, trial, trial_events, focus)
        except ValueError as missing:
            failures["missing_or_misordered_" + str(missing)] += 1

    return dict(
        metrics_ns={name: stats(values) for name, values in metrics.items()},
        failures=dict(failures),
        malformed_lines=malformed,
        attempted=len(trials),
    )


def record_trial_metrics(metrics, trial, events, focus):
    """Append the span durations of one trial; ValueError names the missing event."""
    key_in = find_event(events, "key_in", arg=f"{trial.key_code}:1")
    action = find_event(events, "action", key_in, "focus" if focus else "terminal")

    if focus:
        effect = find_event(events, "focus", key_in)
    else:
        spawn = find_event(events, "spawn", key_in)
        effect = find_event(events, "map", spawn)

    frame = find_event(events, "frame", effect)

    def stamp(index):
        return events[index].stamp_ns

    metrics["dispatch"].append(stamp(action) - stamp(key_in))
    metrics["send_frame"].append(stamp(frame) - trial.send_ns)

    if focus:
        metrics["key_frame"].append(stamp(frame) - stamp(key_in))
    else:
        metrics["key_spawn"].append(stamp(spawn) - stamp(key_in))
        metrics["spawn_map"].append(stamp(effect) - stamp(spawn))
        metrics["map_frame"].append(stamp(frame) - stamp(effect))


def next_step(index, anchor, other):
    """Focus alternates between two clients; launch re-injects Super+Return."""
    if other is None:
        return FocusStep("Super+Return", KEY_ENTER, anchor, "leave")

    width, height = (int(part) for part in bench_session.SIZE.split("x"))
    # Ultrawide outputs use the centered layout: the second window sits right of the anchor.
    mirrored = width >= 3 * height
    right, left = ("Super+Right", KEY_RIGHT), ("Super+Left", KEY_LEFT)

    if index % 2 == 0:
        combo, key = left if mirrored else right
        return FocusStep(combo, key, anchor, "enter")

    combo, key = right if mirrored else left

    return FocusStep(combo, key, other, "enter")


def latency(scenario, n, load, measure_cpu=False):
    """Run `n` measured trials (after warm-up) and return the analyzed result."""
    with session(trace=n + WARMUP) as s:
        if load:
            s.workers()

        redraw = os.environ.get("WM_BENCH_FOCUS_REDRAW") == "1" and scenario == "focus"
        shape = dict(mode="activate-frames", damage="full") if redraw else {}
        anchor = s.surface(load, content="browser" if redraw else None, **shape)
        other = s.surface(content="browser", **shape) if scenario == "focus" else None
        redraws_before = bench_session.REDRAWS[0]

        if other:
            receive(anchor, "leave")

        trials = []
        cpu = 0

        for index in s.trials(n):
            step = next_step(index, anchor, other)
            record_cpu = measure_cpu and index >= WARMUP

            if record_cpu:
                before = bench_session.cpu_time(s.wm.pid)

            sent = s.send(step.combo)

            try:
                receive(step.target_client, step.client_event)
                timed_out = False
            except TimeoutError:
                timed_out = True

            if redraw and not timed_out:
                # Both windows restyle (one deactivates, one activates): wait for each
                # redraw's frame callback so the CPU sample covers commit and compose.
                for client in (anchor, other):
                    receive(client, "redraw")

            end = CLOCK()

            if record_cpu:
                cpu += bench_session.cpu_time(s.wm.pid) - before

            if index >= WARMUP:
                trials.append(Trial(sent, end, step.key_code, timed_out))

            if timed_out:
                if index < WARMUP:
                    raise RuntimeError("warm-up timed out: " + step.combo)

                break  # lost synchronization; do not borrow the next effect

            if not other:
                s.send("Super+D")
                receive(anchor, "enter")

        s.finish()
        result = analyze((s.path / "trace").read_text(), trials, scenario)
        cpu_fields = {"wm_cpu_ns_per_frame": cpu / n} if measure_cpu else {}

        if redraw:
            redraws = (bench_session.REDRAWS[0] - redraws_before) / (n + WARMUP)
            cpu_fields["client_redraws_per_focus"] = redraws
            print("client_redraws_per_focus", redraws, file=sys.stderr)

        return dict(
            scenario=scenario,
            requested=n,
            load=load,
            workers=WORKERS if load else 0,
            animated_surfaces=int(load),
            pacing="keyboard focus events",
            warmup=WARMUP,
            **cpu_fields,
            **result,
        )
