"""Session lock flows: lock client, input isolation, auth and crash behavior."""

import os
import stat
import subprocess as sp


from flow_session import BIN, line

CLIENT = 200

# Simulates the result of a PAM authentication and account check.
FAKE_HELPER = """#!/usr/bin/env python3
import sys
sys.exit(sys.argv[1:] != ["stilra-lock", "tester", "authenticate", "acct_mgmt"]
         or sys.stdin.buffer.read() != b"secret\\n")
"""

# Bound to Super+L: runs the lock screen with its stdout on a FIFO the flow reads.
LAUNCHER = """#!/bin/sh
exec "{lock}" > "{fifo}"
"""

CORNERS = ((5, 5), (315, 5), (5, 235), (315, 235))


def executable(path, text):
    path.write_text(text)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)

    return path


def lock_env(directory):
    helper = executable(directory / "chkpwd", FAKE_HELPER)

    return {
        "LOCK_HELPER": str(helper),
        "LOCK_USER": "tester",
        "LOCK_WALLPAPER": str(directory / "none"),
        "PATH": f"{BIN}:{os.environ['PATH']}",
    }


def lock_client(s):
    """The lock screen with stdout piped; its lines tell `locked`, `drawn`, `denied`."""
    return s.process([BIN / "lock"], stdout=sp.PIPE, stderr=sp.PIPE)


def wait_drawn(p):
    line(p.stdout, rb"^locked$")
    line(p.stdout, rb"^drawn$")
