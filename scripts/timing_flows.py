"""Headless shutdown, stall watchdog and frame pacing flows."""

import os
import re
import signal
import subprocess as sp
import time

from flow_session import BIN, HELPER, line, session


def signals():
    for sig in (signal.SIGHUP, signal.SIGQUIT, signal.SIGTERM, signal.SIGALRM):
        with session() as s:
            s.client(95)
            s.wm.send_signal(sig)
            assert s.wm.wait() == 0
            assert not (s.path / "wm-test").exists() and not (s.path / "wm-test.lock").exists()
            assert " map " in (s.path / "trace").read_text()

    with (
        session(env={"WM_TEST_TIME_SCALE": "100"}) as s,
        session(
            env={"WM_TEST_STALL_WATCHDOG": "1", "WM_TEST_TIME_SCALE": "100"}, config=""
        ) as stalled,
    ):
        # A trace FIFO without a reader stalls normal shutdown after SIGTERM.
        os.mkfifo(s.path / "trace")
        s.wm.terminate()
        # Atomic config replacement wakes epoll and blocks dispatch opening the FIFO.
        fifo = stalled.path / "stalled-config"
        os.mkfifo(fifo)
        fifo.replace(stalled.path / "config/stilra/config")
        shutdown_status = s.wm.wait()
        assert shutdown_status == 128 + signal.SIGTERM, shutdown_status
        watchdog_status = stalled.wm.wait()
        assert watchdog_status == 128 + signal.SIGALRM, watchdog_status


def pace():
    size = "1280x720"
    # This deadline regression holds pixels fixed while committing full-output damage.
    env = {
        "WM_BENCH_SIZE": size,
        "WM_BENCH_CONTENT": "synthetic-solid",
        "WM_BENCH_DAMAGE": "full",
    }

    with session("--size", size, "--refresh", "50", env=env) as s:
        info = sp.check_output(["wayland-info"], env=s.env, text=True)
        assert re.search(r"refresh: 50(?:\.0+)? Hz", info), info
        load = s.process([BIN / "wm-bench", "surface", "progress", "12"], stdout=sp.PIPE)
        line(load.stdout, b"12 frames")
        s.finish()
        rows = [row.split() for row in (s.path / "trace").read_text().splitlines()]
        ticks = [
            (int(stamp), int(deadline))
            for stamp, event, deadline in rows
            if event == "callback-tick"
        ]
        frames = sum(row[1] == "frame" for row in rows)
        assert len(ticks) >= 12 and frames >= 12, (ticks, frames)
        # A late wakeup or a slow client can skip grid slots.
        period = 20_000_000
        assert all(0 < deadline <= stamp and deadline % period == 0 for stamp, deadline in ticks), (
            ticks
        )
        deadlines = [deadline for _, deadline in ticks]
        assert all(a < b for a, b in zip(deadlines, deadlines[1:])), ticks


def tearing_control():
    for hint, config, expected in (
        ("async", None, ["vsync", "async", "vsync"]),
        ("vsync", None, ["vsync"]),
        ("async", "allow-tearing = off\n", ["vsync"]),
    ):
        with session(config=config) as s:
            client = s.process([HELPER, "95", "fullscreen-initial", hint], stderr=sp.PIPE)
            line(client.stderr, b"entered")
            assert s.pixels() == bytes([95]) * (320 * 240 * 3)
            s.send("2")
            line(client.stderr, rb"fullscreen=false")
            s.pixels()
            events = s.finish()
            assert ["present", "path=direct"] in events
            assert [value for event, value in events if event == "flip"] == expected


def presentation():
    with session("--refresh", "30", env={"WM_TEST_TIME_SCALE": "100"}) as s:
        disconnected = s.process([HELPER, "75", "presentation", "disconnect"], stderr=sp.PIPE)
        _, output = disconnected.communicate()
        assert disconnected.returncode == 0, output
        assert b"clock 1\n" in output and b" 9\n" not in output, output

        start = time.monotonic_ns()
        client = s.process([HELPER, "75", "presentation"], stderr=sp.PIPE)
        _, output = client.communicate()
        end = time.monotonic_ns()
        assert client.returncode == 0, output
        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert [int(row[1]) for row in rows] == [1, 2, 3, 5], output
        assert [row for row in output.splitlines() if row.startswith(b"sync ")] == [
            b"sync 1",
            b"sync 2",
            b"sync 3",
            b"sync 5",
        ], output
        assert [row for row in output.splitlines() if row.startswith(b"discarded ")] == [
            b"discarded 4",
            b"discarded 6",
            b"discarded 7",
        ], output
        assert b"clock 1\n" in output
        period = 1_000_000_000 // 30
        assert all(int(row[3]) == period for row in rows), rows
        assert rows[0][2:] == rows[1][2:], rows
        ticks = [int(row[2]) for row in rows[1:]]
        seq = [int(row[4]) for row in rows[1:]]
        assert start <= ticks[0] < ticks[1] < ticks[2] <= end, ticks
        assert seq == list(range(seq[0], seq[0] + 3)), seq

        for a, b in zip(ticks, ticks[1:]):
            delta = b - a
            assert (
                delta >= period * 3 / 4 and abs(delta - round(delta / period) * period) < 8_000_000
            ), ticks

        events = [row for row in s.finish() if row[0].startswith("presentation-")]
        assert [row[0].removeprefix("presentation-") for row in events] == [
            "presented",
            "presented",
            "presented",
            "discarded",
            "presented",
            "discarded",
            "discarded",
        ], events
        assert len({row[1] for row in events[:-1]}) == 1 and events[-1][1] != events[0][1], events
