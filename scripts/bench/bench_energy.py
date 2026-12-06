"""Short fixed-rate light-load windows for Stage 2 process energy counters."""

from pathlib import Path
import subprocess as sp
import time

from bench_drag import PointerClient
from bench_deadline import scenario_deadline
import bench_session as bench
from session_io import log_lines

DURATION_SECONDS = 1.2
FOOT = ("foot", "-o", "cursor.blink=yes", "/bin/sh")


def wait_until(deadline):
    # This is the workload clock. Readiness is still measured by client events.
    remaining = deadline - time.monotonic()

    if remaining > 0:
        time.sleep(remaining)


def rate(actions, hz):
    start = time.monotonic()

    for index in range(round(DURATION_SECONDS * hz)):
        wait_until(start + index / hz)
        actions(index)

    wait_until(start + DURATION_SECONDS)


def resource_window(session, operation):
    session.mark("measured")
    bench.resource_observer.get()(session.wm.pid, "start")
    operation()
    session.finish()


def cursor(_count):
    with bench.session() as session:
        target = session.process([session.bench, "surface", "ready-motion"], stdout=sp.PIPE)
        bench.receive(target, "shown")
        pointer = PointerClient(session)
        x, y = (int(value) // 2 for value in bench.SIZE.split("x"))
        pointer.command(f"move {x} {y}")
        resource_window(
            session, lambda: rate(lambda i: pointer.command(f"move {x + i % 16} {y}"), 60)
        )

    return {"Light load: cursor at 60 Hz": []}


def video(_count):
    with bench.session() as session:
        client = session.process(
            [session.bench, "surface", "step"],
            env=session.env | {"WM_BENCH_CONTENT": "video", "WM_BENCH_DAMAGE": "full"},
            stdin=sp.PIPE,
            stdout=sp.PIPE,
        )
        bench.receive(client, "shown")

        def next_frame(_index):
            client.stdin.write(b"next\n")
            bench.receive(client, "shown")

        resource_window(session, lambda: rate(next_frame, 30))

    return {"Light load: video at 30 fps": []}


def terminal(operation):
    with bench.session() as session:
        session.process(FOOT)

        with scenario_deadline(bench.TIMEOUT, label="foot first map"):
            path = Path(session.env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"
            events = log_lines(path, session.stack)
            next(line for line in events if b'app_id=Some("foot")' in line and b"first map" in line)
            events.close()

        resource_window(session, lambda: operation(session))


def blink(_count):
    terminal(lambda _: time.sleep(DURATION_SECONDS))
    return {"Light load: blinking foot": []}


def typing(_count):
    terminal(lambda session: rate(lambda i: session.send("asdf"[i % 4]), 8))
    return {"Light load: typing in foot": []}
