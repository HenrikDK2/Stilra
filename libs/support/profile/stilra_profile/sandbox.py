"""Capture a private session between socket readiness and compositor teardown."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import tempfile
from threading import Event
import time

from .gpu_state import GpuState, INTERVAL_NS
from .evidence import identity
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

        gpu = GpuState(self.pid)
        next_gpu = next_sample = self.started_ns

        with (
            (self.directory / "samples.jsonl").open("w") as stream,
            (self.directory / "gpu-state.jsonl").open("w") as gpu_stream,
        ):
            while not self.finished.is_set():
                now = time.monotonic_ns()

                if now >= next_sample:
                    sample(self.sampler, stream)
                    next_sample += ((now - next_sample) // SAMPLE_NS + 1) * SAMPLE_NS

                if gpu.targets and now >= next_gpu:
                    gpu.write(gpu_stream)
                    next_gpu += ((now - next_gpu) // INTERVAL_NS + 1) * INTERVAL_NS

                wake = min(next_sample, next_gpu) if gpu.targets else next_sample
                self.finished.wait(max(0, wake - time.monotonic_ns()) / 1e9)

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
            **identity(),
            "wm_pid": self.pid,
            "wayland_display": self.session.display,
            "os_release": os.uname().release,
            "duration_ns": elapsed,
            "start_mono_ns": self.started_ns,
            "mode": "sandbox",
            "deep_perf": False,
            "collector_cpu_ns": cpu_ns,
            "collector_cpu_percent": 100 * cpu_ns / elapsed,
            "clock_ticks": TICKS,
            "sample_interval_ns": SAMPLE_NS,
            "diagnostics": build_metadata(self.sampler.sampled_pids, self.env),
            "missing_component_dumps": self.session.finish_components(endpoints, self.directory),
        }
        (self.directory / "capture.json").write_text(json.dumps(metadata, indent=2) + "\n")
        report(self.directory, runtime=self.session.runtime)
