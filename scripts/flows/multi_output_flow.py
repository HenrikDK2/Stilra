"""Two headless outputs side by side (`--outputs 2`, 320x240 each): windows
on each output, workspace per output, pointer crossing, moving windows across."""

import subprocess as sp

from flow_session import BIN, session

FOCUS = bytes([68, 164, 218])
BG = bytes([21, 24, 30])

# Interior points of the left (WM-1) and right (WM-2) output.
LEFT = (160, 120)
RIGHT = (480, 120)


def pointer(s, *args):
    """One pointer command; returns after wm handled it."""
    sp.run([BIN / "wm-bench", "pointer", *map(str, args)], env=s.env, stdout=sp.DEVNULL, check=True)


def gray(level):
    return bytes([level] * 3)


def outputs_windows():
    """A window opens on the output under the pointer; the other output keeps its own."""
    with session("--outputs", "2") as s:
        s.client(31)
        s.frame((*LEFT, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # Crossing onto the right output focuses it; new windows open there.
        pointer(s, "move", *RIGHT)
        s.client(63)
        s.frame((*LEFT, 31), (*RIGHT, 63), (320, 0, FOCUS))
        trace = s.finish()

    left = ["output", "WM-1", "canvas", "0,0", "320x240", "logical", "0,0", "scale", "1"]
    right = ["output", "WM-2", "canvas", "320,0", "320x240", "logical", "320,0", "scale", "1"]
    assert left in trace, trace
    assert right in trace, trace
    assert ["output-focus", "WM-2"] in trace, trace


def outputs_workspaces():
    """Each output shows its own workspace; switching to one shown elsewhere focuses that output."""
    with session("--outputs", "2") as s:
        s.client(31)
        pointer(s, "move", *RIGHT)
        s.client(63)

        # Workspace 3 replaces workspace 2 on the focused right output only.
        s.send("Super+3")
        s.frame((*LEFT, 31), (*RIGHT, BG))

        # Workspace 1 is on the left output: focus moves there, nothing is hidden.
        s.send("Super+1")
        s.frame((*LEFT, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # Workspace 2 is shown nowhere now: it replaces workspace 1 on the focused left output.
        s.send("Super+2")
        s.frame((*LEFT, 63), (*RIGHT, BG))
        s.finish()


def outputs_move_window():
    """Swapping past the last window moves it to the neighbour output and follows it."""
    with session("--outputs", "2") as s:
        s.client(31)
        pointer(s, "move", *RIGHT)
        s.client(63)

        s.send("Super+Shift+Left")
        s.frame((80, 120, 63), (240, 120, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # The first swap stays on the output; the second crosses back.
        s.send("Super+Shift+Right")
        s.frame((80, 120, 31), (240, 120, 63), (*RIGHT, BG), (160, 0, FOCUS))
        s.send("Super+Shift+Right")
        s.frame((*LEFT, 31), (*RIGHT, 63), (320, 0, FOCUS))
        s.finish()


MULTI_OUTPUT_FLOWS = (outputs_windows, outputs_workspaces, outputs_move_window)
