"""Headless shutdown, stall watchdog and frame pacing flows."""

import os
import re
import signal
import subprocess as sp

from flow_session import BIN, line, session


def signals():
    for sig in (signal.SIGHUP, signal.SIGQUIT, signal.SIGTERM, signal.SIGALRM):
        with session() as s:
            s.client(95)
            s.wm.send_signal(sig)
            assert s.wm.wait() == 0
            assert not (s.path/"wm-test").exists() and not (s.path/"wm-test.lock").exists()
            assert " map " in (s.path/"trace").read_text()

    with session(env={"WM_TEST_TIME_SCALE": "100"}) as s, session(env={"WM_TEST_STALL_WATCHDOG": "1", "WM_TEST_TIME_SCALE": "100"}, config="") as stalled:
        # A trace FIFO without a reader stalls normal shutdown after SIGTERM.
        os.mkfifo(s.path / "trace")
        s.wm.terminate()
        # Atomic config replacement wakes epoll and blocks dispatch opening the FIFO.
        fifo = stalled.path / "stalled-config"
        os.mkfifo(fifo)
        fifo.replace(stalled.path / "config/wm/config")
        assert s.wm.wait() == 128 + signal.SIGTERM
        assert stalled.wm.wait() == 128 + signal.SIGALRM


def pace():
    size = "5120x1440"
    env = {"WM_TEST_TIME_SCALE": "2", "WM_BENCH_SIZE": size}
    with session("--size", size, "--refresh", "50", env=env) as s:
        info = sp.check_output(["wayland-info"], env=s.env, text=True)
        assert re.search(r"refresh: 50(?:\.0+)? Hz", info), info
        load = s.process([BIN/"wm-bench", "surface", "progress", "12"], stdout=sp.PIPE)
        line(load.stdout, b"12 frames")
        s.finish()
        rows = (s.path/"trace").read_text().splitlines()
        frames = [int(row.split()[0]) for row in rows if row.split()[1] == "frame"]
        # Each callback triggers a full-damage commit. Skip map and first import.
        steady = frames[2:12]
        assert len(steady) == 10, frames
        period = 20_000_000
        for index, stamp in enumerate(steady):
            assert abs(stamp - steady[0] - index * period) < period / 3, steady
