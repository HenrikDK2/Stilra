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
    with session("--refresh", "1000") as s:
        info = sp.check_output(["wayland-info"], env=s.env, text=True)
        assert re.search(r"refresh: 1000(?:\.0+)? Hz", info), info
        load = s.process([BIN/"wm-bench", "surface", "progress", "16"], stdout=sp.PIPE)
        line(load.stdout,b"16 frames")
        s.finish()
        frames = [int(row.split()[0]) for row in (s.path/"trace").read_text().splitlines() if row.split()[1]=="frame"]
        assert len(frames)>=16 and frames[15]-frames[0]>=14_000_000
