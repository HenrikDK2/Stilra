"""Stage 2 screen-sharing copy workloads."""

import os
import subprocess as sp
from unittest.mock import patch

import bench_session as bench
from desktop_core import events


def capture_copy(count, kind="shm"):
    """Time the compositor copy for full-output SHM sharing."""
    with patch.dict(os.environ, {"WM_BENCH_CONTENT": "photo", "WM_BENCH_DAMAGE": "full"}):
        with bench.session(trace=count + bench.WARMUP) as session:
            session.surface(animate=True)
            helper = session.bench.parent / "examples/flow-client"
            command = [helper, f"capture-{kind}", "-"]

            if kind == "window":
                command.append("")

            client = session.process(
                command,
                stdin=sp.PIPE,
                stderr=sp.STDOUT,
                stdout=sp.PIPE,
            )
            ready = bench.receive(client)

            if not ready.startswith("capture ready "):
                raise ValueError(f"capture setup failed: {ready}")

            for _ in session.trials(count):
                client.stdin.write(b"f\n")
                client.stdin.flush()
                bench.receive(client, "capture requested")
                delivery = bench.receive(client)

                if not delivery.startswith("captured "):
                    raise ValueError(f"capture failed: {delivery}")

            samples = [
                int(arg.split("copy-ns=", 1)[1].split()[0])
                for _, name, arg in events(session)
                if name == "capture-frame"
            ]

    operation = "Output share copy" if kind == "shm" else f"Share copy ({kind})"

    return {operation: samples[bench.WARMUP :]}


def capture_sealed(count):
    return capture_copy(count, kind="sealed")


def capture_window(count):
    return capture_copy(count, kind="window")
