"""Idle notification, idle inhibit, the built-in idle policy and output power."""

import subprocess as sp


from flow_session import HELPER, line

# 1000x: a 5000 ms client timeout is 5 ms; a 60 s stage is 60 ms.
IDLE_ENV = {"WM_TEST_IDLE": None, "WM_TEST_TIME_SCALE": "1000"}
NO_STAGES = "idle {\n dim = off\n lock = off\n screen-off = off\n}\n"
BACKGROUND = bytes([21, 24, 30])
DIMMED = bytes([8, 9, 11])
BLACK = bytes([0, 0, 0])


def start(s, *args):
    return s.process([HELPER, *args], stderr=sp.PIPE)


def notifier(s, timeout_ms, *options):
    """An idle notification client, ready to be notified."""
    client = start(s, "proto-idle-notify", str(timeout_ms), *options)
    line(client.stderr, b"idle ready")

    return client
