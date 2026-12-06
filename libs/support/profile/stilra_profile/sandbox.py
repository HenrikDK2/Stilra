"""Capture a private session between socket readiness and compositor teardown."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import tempfile
from threading import Event
import time

from .metadata import build_metadata
from .proc import Sampler, TICKS
from .record import SAMPLE_NS, sample
from .report import report
from .session import Session


class Capture:
    """Sample a sandbox session whose trace rings were enabled at process startup."""

    def __init__(self, env, pid=None, *, label=None):
        self.env = env
        self.session = Session(env)
        self.pid = pid if pid is not None else self.session.request("status")
        self.directory = Path(
            tempfile.mkdtemp(prefix=f"{label or self.session.display}-", dir=env["WM_PROFILE"])
        )
        self.sampler = Sampler(self.session, self.pid)
        self.finished = Event()
        self.started_ns = time.monotonic_ns()
        self.worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="profile-sampler")
        self.result = self.worker.submit(self.collect)

    def collect(self):
        cpu_started = time.thread_time_ns()

        with (self.directory / "samples.jsonl").open("w") as stream:
            sample(self.sampler, stream)

            while not self.finished.wait(SAMPLE_NS / 1e9):
                sample(self.sampler, stream)

            sample(self.sampler, stream)

        return time.thread_time_ns() - cpu_started

    def finish(self):
        if self.finished.is_set():
            return

        self.finished.set()
        self.worker.shutdown()
        cpu_ns = self.result.result()
        elapsed = time.monotonic_ns() - self.started_ns
        endpoints = self.session.components()
        self.session.request(f"dump {self.directory}")
        metadata = {
            "wm_pid": self.pid,
            "wayland_display": self.session.display,
            "os_release": os.uname().release,
            "duration_ns": elapsed,
            "collector_cpu_ns": cpu_ns,
            "collector_cpu_percent": 100 * cpu_ns / elapsed,
            "clock_ticks": TICKS,
            "sample_interval_ns": SAMPLE_NS,
            "diagnostics": build_metadata(self.sampler.sampled_pids, self.env),
            "missing_component_dumps": self.session.finish_components(endpoints, self.directory),
        }
        (self.directory / "capture.json").write_text(json.dumps(metadata, indent=2) + "\n")
        report(self.directory)
