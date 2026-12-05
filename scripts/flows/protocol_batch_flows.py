"""Flows for small compositor protocols: decoration, buffers, hints, dialogs, timing."""

import subprocess as sp

from flow_session import HELPER, line, session


def decoration():
    with session() as s:
        client = s.process([HELPER, "proto-decoration"], stderr=sp.PIPE)

        # The first configure, then one answer each to `set_mode` and `unset_mode`.
        for _ in range(3):
            line(client.stderr, b"decoration Value\\(ServerSide\\)")

        line(client.stderr, b"decoration Value\\(ServerSide\\)")
        line(client.stderr, b"decoration error")
        assert client.wait() == 0
        s.finish()


def named_flows():
    """Protocol batch flows by name, for the session-smoke runner."""
    return {
        "decoration": decoration,
    }
