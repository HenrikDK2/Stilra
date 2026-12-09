"""Synthetic captures with one injected defect each (the diagnosis evaluation corpus).

Each case writes the files `stilra-profile report` reads: wm.trace.json, capture.json,
session.json, frames.jsonl and samples.jsonl. The events use the real trace names and
argument layouts from docs/performance/trace-contract.md, so a report regression shows
here. Live-session captures replace these when a defect can be reproduced by a client.
"""

import json
from pathlib import Path

MS = 1_000_000
T0 = 10_000_000_000
PID = 1000
MAIN = 100
REFRESH_NS = 8_333_333


class Trace:
    def __init__(self, seconds):
        self.seconds = seconds
        self.events = []
        self.frames = []
        self.samples = []
        self.overwritten = 0
        self.collector_cpu = 0.1

    def span(self, name, at, dur, a=(0, 0, 0, 0), tid=MAIN):
        args = {f"arg{i}": v for i, v in enumerate((*a, 0, 0, 0, 0)[:4])}
        self.events.append(
            {
                "name": name,
                "ph": "X",
                "ts": (T0 + at) / 1000,
                "dur": dur / 1000,
                "pid": PID,
                "tid": tid,
                "args": args,
            }
        )

    def mark(self, name, at, a=(0, 0, 0, 0)):
        args = {f"arg{i}": v for i, v in enumerate((*a, 0, 0, 0, 0)[:4])}
        self.events.append(
            {"name": name, "ph": "i", "ts": (T0 + at) / 1000, "pid": PID, "tid": MAIN, "args": args}
        )

    def wake(self, at, dur, token=100):
        self.span("event-handler", at, dur, (token,))

    def frames_at(self, rate, begin=0, end=None, compose=300_000, nest=None):
        end = self.seconds * 1e9 if end is None else end
        step = 1e9 / rate
        at = begin
        n = len(self.frames)

        while at < end:
            self.wake(int(at), compose + 100_000)
            self.span("compose", int(at) + 50_000, compose)

            for name, share in (nest or {}).items():
                self.span(name, int(at) + 60_000, int(compose * share))

            self.mark("output-frame", int(at), (n, 1, REFRESH_NS, 0))
            n += 1
            at += step

    def commits(
        self, surface, rate, dur, begin=0, end=None, kind=1, size=(2560, 1440), damage=0.5, pid=5490
    ):
        end = self.seconds * 1e9 if end is None else end
        step = 1e9 / rate
        at = begin + 7 * surface % 1000 * 1000
        area = size[0] * size[1]
        self.mark("surface-owner", begin, (surface, pid, 77, 0))

        while at < end:
            self.wake(int(at), dur + 20_000)
            self.mark(
                "surface-buffer",
                int(at),
                (surface, kind | (0x34325258 << 32), 0, size[0] << 32 | size[1]),
            )
            self.mark("surface-buffer-geometry", int(at), (surface, 0, int(area * damage), 0))
            self.span("client-commit", int(at) + 10_000, dur, (surface, pid, 0, 1))
            at += step

    def keys(self, rate, begin, end, surfaces=(46, 49)):
        step = 1e9 / rate
        at, i = begin, 0

        while at < end:
            self.mark("key-dispatch", int(at), (30 + i, 1, int(at), 0))
            self.mark(
                "key-delivery-surface", int(at), (surfaces[i % len(surfaces)], 30 + i, i, int(at))
            )
            at += step
            i += 1

    def memory(self, source, surface, value, at=0):
        self.events.append(
            {
                "name": f"memory:{source}",
                "ph": "C",
                "ts": (T0 + at) / 1000,
                "pid": PID,
                "tid": 0,
                "args": {"id": surface, "value": value, "width": 5120, "height": 1440},
            }
        )

    def grow(self, name, pid, start_mib, end_mib, step_s=2):
        count = int(self.seconds / step_s) + 1

        for i in range(count):
            mib = start_mib + (end_mib - start_mib) * i / (count - 1)
            row = {
                "pid": pid,
                "started": 9,
                "name": name,
                "utime": 100 * i,
                "stime": 0,
                "pss_kib": int(mib * 1024),
                "uss_kib": 1,
                "rss_kib": 1,
                "fds": 3,
                "threads": [],
                "gpu_engine_ns": {},
            }
            sample = {
                "mono_ns": T0 + i * step_s * 10**9,
                "system": {"psi": {}, "cpu_freq_khz": None, "load": None},
            }
            self.samples.append({**sample, "processes": [row]})

    def frame_rows(self, rate, surface=5, app="foot", pid=6300, same=True):
        """Presented frames of one output; `same` keeps the surface commit identical."""
        step = int(1e9 / rate)

        for n in range(int(self.seconds * rate)):
            at = T0 + n * step
            commit = 1 if same else n + 1
            surfaces = [
                {
                    "surface_id": surface,
                    "app_id": app,
                    "owner_pid": pid,
                    "commit_sequence": commit,
                    "commit_received_ns": at - 2 * MS,
                    "commit_applied_ns": at - MS,
                    "commit_to_photon_ns": 3 * MS,
                }
            ]
            self.frames.append(
                {
                    "output": "DP-1",
                    "frame": n,
                    "frame_ns": at,
                    "presented_ns": at + MS,
                    "duration_ns": 300_000,
                    "refresh_ns": REFRESH_NS,
                    "stages_ns": {"compose": 300_000},
                    "miss_reason": None,
                    "surfaces": surfaces,
                }
            )

    def write(self, directory):
        directory = Path(directory)
        directory.mkdir(parents=True, exist_ok=True)
        trace = {
            "processId": PID,
            "processStartTicks": 5000,
            "droppedEvents": 0,
            "overwrittenEvents": self.overwritten,
            "profile": {},
            "traceEvents": self.events,
        }
        (directory / "wm.trace.json").write_text(json.dumps(trace))
        capture = {
            "clock_ticks": 100,
            "wayland_display": "wayland-0",
            "os_release": "eval",
            "duration_ns": int(self.seconds * 1e9),
            "start_mono_ns": T0,
            "collector_cpu_percent": self.collector_cpu,
        }
        session = {
            "outputs": [
                {"name": "DP-1", "width": 5120, "height": 1440, "refresh_mhz": 120000, "scale": 1}
            ]
        }
        (directory / "capture.json").write_text(json.dumps(capture))
        (directory / "session.json").write_text(json.dumps(session))
        (directory / "frames.jsonl").write_text("".join(json.dumps(f) + "\n" for f in self.frames))
        (directory / "samples.jsonl").write_text(
            "".join(json.dumps(s) + "\n" for s in self.samples)
        )
