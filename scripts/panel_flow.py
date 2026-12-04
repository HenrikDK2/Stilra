"""Exclusive layer geometry and keyboard focus on a private output."""

import signal
import subprocess as sp

from flow_session import BIN, HELPER, line, session
from layout_flow import BG, DIM, FOCUS


def zones():
    with session(config="gaps {\n outer = 4\n}\n") as s:
        window = s.client(40)

        for unmap in (True, False):
            rail = s.process([HELPER, "255", "rail"], stderr=sp.PIPE)
            line(rail.stderr, b"rail mapped")
            s.pixels((0, 12, BG), (7, 12, BG), (8, 12, 255), (84, 12, FOCUS), (88, 12, 40))
            s.send("z")
            line(window.stderr, b"key 44")
            sp.run(
                [BIN / "wm-bench", "pointer", "move", "12", "30"],
                env=s.env,
                stdout=sp.DEVNULL,
                check=True,
            )

            for state in ("down", "up"):
                sp.run(
                    [BIN / "wm-bench", "pointer", "button", "left", state],
                    env=s.env,
                    stdout=sp.DEVNULL,
                    check=True,
                )

            line(rail.stderr, b"entered")
            s.send("d")
            line(rail.stderr, b"rail mapped")
            s.pixels((7, 12, BG), (82, 12, 255), (84, 12, DIM), (88, 12, 40))

            if unmap:
                s.send("u")
                line(window.stderr, b"entered")
            else:
                rail.send_signal(signal.SIGTERM)
                rail.wait()
                line(window.stderr, b"entered")

            s.pixels((4, 12, FOCUS), (8, 12, 40))
            rail.terminate()
            rail.wait()

        s.finish()
