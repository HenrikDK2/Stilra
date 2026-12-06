"""Direct-capture policy flows: refusal, consent answers, saved answers, list gating."""

import os
import subprocess as sp

from flow_session import HELPER, line

EXE = os.path.realpath(HELPER)
ASK = {"WM_TEST_SHARE_DIRECT": "ask"}
OUTPUT = f"consent:{EXE}::0:WM-1"
TOPLEVELS = f"consent:{EXE}::1:"


class Client:
    """A policy client: stdin commands, one stderr line per observation."""

    def __init__(self, s, mode, helper=HELPER, **options):
        self.process = s.process([helper, mode], stdin=sp.PIPE, stderr=sp.PIPE, **options)

    def send(self, text):
        self.process.stdin.write(f"{text}\n".encode())
        self.process.stdin.flush()

    def expect(self, pattern):
        return line(self.process.stderr, pattern.encode())

    def exit(self):
        self.send("x")
        assert self.process.wait() == 0
