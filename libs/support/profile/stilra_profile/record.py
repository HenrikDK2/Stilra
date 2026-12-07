"""Own sampling, control readiness and export for a single recording."""

from contextlib import ExitStack, contextmanager
import json
import os
import select
import signal
import socket
import time

from .gpu_state import GpuState, INTERVAL_NS
from .evidence import identity
from .perf import Perf
from .metadata import build_metadata
from .proc import Sampler, TICKS
from .report import report

SAMPLE_NS = 2_000_000_000


@contextmanager
def signals():
    def interrupt(_number, _frame):
        raise KeyboardInterrupt

    before = signal.signal(signal.SIGTERM, interrupt)

    try:
        yield
    finally:
        signal.signal(signal.SIGTERM, before)


def sample(sampler, output):
    snapshot = sampler.sample()
    output.write(json.dumps(snapshot, separators=(",", ":"), allow_nan=False) + "\n")
    output.flush()


def run(sampler, output, listener, directory, deadline, ready, gpu, gpu_output):
    begin = time.monotonic_ns()
    cpu_begin = time.process_time_ns()
    sample(sampler, output)
    next_sample = begin + SAMPLE_NS
    next_gpu = begin if gpu.targets else None
    listener.listen()

    if ready:
        print(directory, flush=True)

    stop_client = None

    try:
        while True:
            now = time.monotonic_ns()

            if deadline is not None and now >= deadline:
                break

            if now >= next_sample:
                sample(sampler, output)
                next_sample += ((now - next_sample) // SAMPLE_NS + 1) * SAMPLE_NS
                continue

            if next_gpu is not None and now >= next_gpu:
                gpu.write(gpu_output)

                next_gpu += ((now - next_gpu) // INTERVAL_NS + 1) * INTERVAL_NS

            wake = min(stamp for stamp in (next_sample, next_gpu, deadline) if stamp is not None)
            readable, _, _ = select.select([listener], [], [], (wake - now) / 1e9)

            if readable:
                client, _ = listener.accept()
                client.settimeout(1)

                try:
                    command = client.recv(32)

                    if command == b"stop":
                        stop_client = client
                        break

                    client.sendall(os.fsencode(directory) + b"\n")
                except OSError:
                    pass
                finally:
                    if client is not stop_client:
                        client.close()
    except KeyboardInterrupt:
        pass

    sample(sampler, output)
    elapsed = time.monotonic_ns() - begin
    cpu_ns = time.process_time_ns() - cpu_begin

    return stop_client, {
        "start_mono_ns": begin,
        "duration_ns": elapsed,
        "collector_cpu_ns": cpu_ns,
        "collector_cpu_percent": 100 * cpu_ns / elapsed,
        "sample_interval_ns": SAMPLE_NS,
        "clock_ticks": TICKS,
    }


def capture(session, duration, responses, *, ready, perf, workload):
    with ExitStack() as stack:
        session.acquire(stack)
        listener = stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_STREAM))
        listener.bind(str(session.control))
        stack.callback(session.control.unlink, missing_ok=True)
        directory = session.capture_path()
        output = stack.enter_context((directory / "samples.jsonl").open("w"))
        stack.enter_context(signals())

        try:
            pid = session.request("start")
        except (OSError, ValueError):
            output.close()
            (directory / "samples.jsonl").unlink()
            directory.rmdir()
            raise

        stop_client = None

        stacks = Perf(directory, [int(pid), *session.components()], perf)
        stack.callback(stacks.close)

        try:
            deadline = time.monotonic_ns() + int(duration * 1e9) if duration else None
            sampler = Sampler(session, pid)
            gpu = GpuState(pid)

            with (directory / "gpu-state.jsonl").open("w") as gpu_output:
                stop_client, metadata = run(
                    sampler, output, listener, directory, deadline, ready, gpu, gpu_output
                )

            if stop_client is not None:
                responses.enter_context(stop_client)
        finally:
            stacks.interrupt()
            endpoints = session.components()

            try:
                session.request(f"dump {directory}")
            except (OSError, ValueError) as error:
                raise ValueError(f"{error}; capture directory is {directory}") from error

        stacks.close()
        output.close()
        metadata.update(
            identity(),
            wm_pid=pid,
            wayland_display=session.display,
            os_release=os.uname().release,
            mode="timed",
            deep_perf=perf,
            workload=workload,
            diagnostics=build_metadata(sampler.sampled_pids),
            missing_component_dumps=session.finish_components(endpoints, directory),
        )
        (directory / "capture.json").write_text(json.dumps(metadata, indent=2) + "\n")
        report(directory, runtime=session.runtime)
        return directory, stop_client


def record(session, duration, *, ready=False, perf=False, workload=None):
    """Record the selected desktop session and return the finished profile path."""
    with ExitStack() as responses:
        directory, stop_client = capture(
            session, duration, responses, ready=ready, perf=perf, workload=workload
        )

        if stop_client is not None:
            try:
                stop_client.sendall(os.fsencode(directory) + b"\n")
            except OSError:
                pass

        return directory
