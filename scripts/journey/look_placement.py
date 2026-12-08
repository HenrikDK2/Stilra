"""Exercise the installed Look client through Stilra's launcher binding."""

import shlex
import shutil
import os
import time

from visuals import BLUE, config_edit, deadline, first_map


def open_layer(desktop, namespace):
    before = desktop.until_frame(lambda frame: frame.pixel(frame.width // 2, 20) == BLUE)
    x = before.width // 2

    def changed_rows(frame):
        return [
            y
            for y in range(4, frame.height, 3)
            if max(abs(a - b) for a, b in zip(frame.pixel(x, y), before.pixel(x, y))) > 25
        ]

    def open_launcher():
        started = time.monotonic_ns()
        desktop.key("Super+space")
        first_map(desktop, rb'app_id=None namespace="' + namespace + rb'"', started)

    opened = desktop.until_frame(lambda frame: len(changed_rows(frame)) > 6, trigger=open_launcher)

    return before, opened, changed_rows(opened)


def centered_launcher(desktop):
    binary = shutil.which("fuzzel", path=desktop.env["PATH"])

    if binary is None:
        return

    desktop.step("keep the ordinary Fuzzel overlay centered")
    config = desktop.home / "fuzzel.ini"
    config.write_text("[main]\nnamespace=fuzzel\nanchor=center\nlayer=overlay\nlines=4\n")
    command = f"{shlex.quote(binary)} --config={shlex.quote(str(config))}"

    with (
        deadline("Fuzzel's overlay did not stay centered or dismiss"),
        config_edit(desktop, lambda text: f"launcher = {command}\n{text}"),
    ):
        before, opened, rows = open_layer(desktop, b"fuzzel")
        assert abs(rows[0] + rows[-1] - opened.height) <= 16, (rows[0], rows[-1], opened.height)
        center = (opened.width // 2 - 24, 0, 48, opened.height)
        desktop.key("Escape")
        desktop.golden(center, before.crop(*center), tolerance=2)


def find_look(path):
    """Look is not in the dev shell: `just journey` builds `.#look` on demand
    (store-cached) and passes its output as JOURNEY_LOOK; one on PATH also works.
    Returns None, with the reason printed, where neither exists."""
    out = os.environ.get("JOURNEY_LOOK")
    found = shutil.which("lookapp", path=f"{out}/bin:{path}" if out else path)

    if found is None:
        print(
            "look placement skipped: no lookapp (JOURNEY_LOOK unset or `nix build .#look` failed)",
            flush=True,
        )

    return found


def look_placement(desktop):
    binary = find_look(desktop.env["PATH"])

    if binary is None:
        return  # The external launcher is optional; find_look printed why.

    desktop.step("open and dismiss the explicitly configured Look launcher")
    config = desktop.home / ".look/config"
    config.parent.mkdir(exist_ok=True)
    config.write_text("launcher_hotkey=none\nlayout=compact\n")

    with (
        deadline("Look's layer did not appear at the expected height or dismiss"),
        config_edit(desktop, lambda text: f"launcher = {shlex.quote(binary)}\n{text}"),
    ):
        before, opened, rows = open_layer(desktop, b"lookapp")

        if opened.width < 600:
            # The client clamps its canvas to the whole small output.
            top = range(4, 33)
        elif opened.height == 720:
            top = range(52, 64)
        else:
            top = range(78, 91)

        assert rows[0] in top, (opened.width, opened.height, rows[0], top)

        # Look's on-demand layer receives keyboard focus after a click.
        x = opened.width // 2
        center = (x - 24, 0, 48, before.height)
        desktop.pointer(f"move {x} {rows[0] + 30}", "button left down", "button left up")
        desktop.key("Escape")
        desktop.golden(center, before.crop(*center), tolerance=2)
