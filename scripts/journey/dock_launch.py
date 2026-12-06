"""Hold a real foot launch before map and watch the dock pixels settle."""

import os
import re
import shlex
import socket
import sys
from pathlib import Path

if __name__ != "__main__":
    from files_cases import appearance, click
    from visuals import config_edit, deadline


FOOT = (22, 126)
NO_WINDOW = (22, 186)
GLOW = (36, 104, 13, 7)
NO_WINDOW_GLOW = (36, 164, 13, 7)
RUNNING = (1, 115, 4, 22)
FOOT_ICON = (31, 116, 19, 19)


def hovered(desktop, point, region):
    previous = appearance(desktop, region)
    frame = desktop.until_frame(
        lambda shot: shot.crop(*region).max_difference(previous) > 4,
        trigger=lambda: desktop.pointer(f"move {point[0]} {point[1]}"),
    )

    return frame.crop(*region)


def pulse(desktop, point, region, baseline):
    first = desktop.until_frame(
        lambda shot: shot.crop(*region).max_difference(baseline) > 20,
        trigger=lambda: click(desktop, *point),
    ).crop(*region)
    desktop.region(
        region,
        lambda crop: crop.max_difference(baseline) > 20 and crop.max_difference(first) > 8,
    )


def clear_ring(shot):
    x = GLOW[0] + GLOW[2] // 2
    y = GLOW[1] + 2

    return max(abs(a - b) for a, b in zip(shot.pixel(x, y), shot.pixel(x, y - 3))) <= 8


def dock_launch(desktop):
    entries = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    gate_path = desktop.home / "foot-launch.sock"
    command = shlex.join([sys.executable, str(Path(__file__).resolve()), str(gate_path)])
    foot = entries / "launch-pulse-foot.desktop"
    foot.write_text(
        f"[Desktop Entry]\nType=Application\nName=Journey foot\nExec={command}\n"
        "Icon=utilities-terminal\nStartupWMClass=pulse-foot-window\n"
    )
    no_window = entries / "launch-pulse-no-window.desktop"
    no_window.write_text(
        "[Desktop Entry]\nType=Application\nName=No window\nExec=true\nIcon=system-run\n"
    )

    def pins(text):
        return re.sub(
            r"(?m)^(\s*dock\s*=).*$", r"\1 launch-pulse-foot launch-pulse-no-window", text
        )

    with socket.socket(socket.AF_UNIX) as gate:
        gate.bind(str(gate_path))
        gate.listen()
        before = appearance(desktop, FOOT_ICON)

        with config_edit(desktop, pins):
            with deadline("foot dock tile did not load"):
                desktop.region(FOOT_ICON, lambda crop: crop.max_difference(before) > 20)

            desktop.step("see foot pulse before its first window maps, then settle")

            with deadline("foot dock icon did not pulse before map"):
                foot_idle = hovered(desktop, FOOT, GLOW)
                running_idle = appearance(desktop, RUNNING)
                pulse(desktop, FOOT, GLOW, foot_idle)

                with gate.accept()[0] as child:
                    child.sendall(b"1")

            with deadline("foot did not map and settle to its running indicator"):
                desktop.mapped(rb'app_id=Some\("pulse-foot-window"\)')
                desktop.until_frame(
                    lambda shot: (
                        shot.crop(*RUNNING).max_difference(running_idle) > 25 and clear_ring(shot)
                    )
                )

            desktop.key("Super+d")

            with deadline("foot running indicator did not clear on close"):
                desktop.golden(RUNNING, running_idle, tolerance=8)

            desktop.step("see a dock launch without a window pulse and time out")

            with deadline("no-window launch did not pulse and fade"):
                idle = hovered(desktop, NO_WINDOW, NO_WINDOW_GLOW)
                pulse(desktop, NO_WINDOW, NO_WINDOW_GLOW, idle)
                desktop.golden(NO_WINDOW_GLOW, idle, tolerance=5)

            desktop.pointer("move 320 400")

    gate_path.unlink()
    foot.unlink()
    no_window.unlink()


if __name__ == "__main__":
    with socket.socket(socket.AF_UNIX) as gate:
        gate.connect(sys.argv[1])

        if gate.recv(1) != b"1":
            sys.exit(0)

    os.execlp("foot", "foot", "--app-id=pulse-foot-window")
