"""Drag real file and browser offers onto the panel at fractional scale."""

import json
import os
import re
import shutil
import subprocess
import time
from contextlib import ExitStack
from pathlib import Path

from apps import application
from directory_events import MOVED_TO, DirectoryEvents
from files_cases import click
from files_fixture import executable_appimage, fixture_png
from frame_pixels import Frame
from session_io import log_lines
from visuals import config_edit, deadline, first_map, replace_wallpaper


RAIL = (0, 88, 83, 232)
MARK = (142, 149, 163)
INSERT = (80, 156)
PITCH = 55
TERMINAL_COLORS = ((119, 90, 187), (32, 24, 51), (238, 221, 255))


def save(desktop, frame, name):
    artifacts = Path("/workspace/.target")

    if artifacts.is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        (artifacts / f"dock-drag-{renderer}-{name}.ppm").write_bytes(frame.crop(*RAIL).ppm())


def marker(frame):
    run = bytes(MARK) * 12
    return next((y for y in range(99, 450) if run in frame.row(y)[: 62 * 3]), None)


def pin_badge(frame, icon_top):
    accent = (245, 165, 36)
    return any(
        frame.pixel(x, y) == accent
        for y in range(icon_top + 20, icon_top + 40)
        for x in range(45, 61)
    )


def drag(desktop, point, target):
    x, y = point
    crossing = (x, y + 15) if x < INSERT[0] else (x + 45, y + 3)
    desktop.pointer(f"move {x} {y}", "button left down", f"move {crossing[0]} {crossing[1]}")
    desktop.pointer(f"move {target[0]} {target[1]}")


def order(config):
    return re.search(r"(?m)^\s*dock\s*=\s*(.+)$", config.read_text())[1].split()


def drop(desktop, config):
    with (
        deadline("dock did not persist the drop"),
        DirectoryEvents(config.parent, MOVED_TO) as events,
    ):
        desktop.pointer("button left up")
        next(name for name in events.names() if name == os.fsencode(config.name))

    return order(config)


def drag_from_files(desktop, folder, interaction):
    started = time.monotonic_ns()

    argv = ["env", "WM_FILES_TRACE=1", "files", folder]

    with application(desktop, argv, stderr=subprocess.PIPE) as process:
        first_map(desktop, rb'app_id=Some\("files"\)', started)

        with deadline("Files did not render the drag source"):
            path = b'path="' + os.fsencode(folder) + b'"'
            assert any(
                line.startswith(b"files-listed n=1 ") and path in line for line in process.stderr
            )
            assert any(line.startswith(b"files-presented") for line in process.stderr)

        interaction()


def terminal_art():
    rim, screen, prompt = map(bytes, TERMINAL_COLORS)
    rows = []

    for y in range(24):
        arrow = 6 + min(y - 8, 16 - y)
        row = bytearray()

        for x in range(24):
            in_screen = 2 <= x < 22 and 4 <= y < 21
            in_prompt = (8 <= y <= 16 and arrow <= x < arrow + 2) or (
                16 <= y <= 17 and 13 <= x < 19
            )
            row.extend(prompt if in_prompt else screen if in_screen else rim)

        rows.append(bytes(row))

    return fixture_png(pixels=rows)


def calendar_art():
    rim = bytes(MARK)
    sheet = bytes((236, 238, 242))
    ink = bytes((54, 62, 68))
    rows = []

    for y in range(24):
        if y < 5 or y >= 22:
            rows.append(rim * 24)
        else:
            marks = ink if y in (10, 11, 15, 16, 19, 20) else sheet
            rows.append(rim * 2 + sheet * 3 + (marks * 2 + sheet * 3) * 3 + sheet * 2 + rim * 2)

    return fixture_png(pixels=rows)


def launch_pin(desktop, position, app):
    started = time.monotonic_ns()
    click(desktop, 44, position)
    first_map(desktop, app, started)
    desktop.key("Alt+F4")


def dock_drag(desktop):
    root = desktop.home / "dock-drag"
    folder = root / "desktop-entry"
    folder.mkdir(parents=True)
    apps = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    icon = root / "terminal.png"
    icon.write_bytes(calendar_art())
    (apps / "dock-drag-anchor.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Calendar\nExec=foot\nIcon={icon}\n"
    )
    entry = folder / "New Terminal.desktop"
    entry.write_text(
        "[Desktop Entry]\nType=Application\nName=New Terminal\n"
        "Exec=foot -a dock-drag-launch\nIcon=utilities-terminal\n"
    )
    artwork = terminal_art()
    foot = Path(shutil.which("foot", path=desktop.env["PATH"]))
    image = executable_appimage(root, foot, artwork)
    image_folder = image.parent
    invalid = root / "invalid"
    invalid.mkdir()
    (invalid / "Read me.txt").write_text("Not a launcher.")
    wallpaper = root / "wallpaper.ppm"
    wallpaper.write_bytes(b"P6\n2 1\n255\n" + bytes((30, 33, 40)) * 2)

    def pins(text):
        text = text.replace("dock = files", "dock = files dock-drag-anchor")
        text = re.sub(r"(?m)^(\s*outline-active\s*=).*$", r"\1 @default", text)

        if re.search(r"(?m)^screenshare\s*\{", text):
            text = re.sub(r"(?m)^(\s*direct\s*=).*$", r"\1 allow", text)
        else:
            text += "\nscreenshare {\n direct = allow\n}\n"

        return replace_wallpaper(text, f"path = {wallpaper}\nmode = fill")

    def pin_entry():
        with deadline("dock did not show the reference tile"):
            before = marker(desktop.until_frame(lambda shot: marker(shot) is not None))

        stages = (("opening", 1, 30), ("parted", 15, 48), ("open", PITCH - 1, PITCH + 1))
        observed = []
        started = time.monotonic_ns()

        def capture(frame):
            shift = (marker(frame) or 0) - before

            if len(observed) < len(stages):
                name, low, high = stages[len(observed)]
                previous = observed[-1] if observed else 0

                if max(low, previous + 4) <= shift <= high and (
                    name != "open" or pin_badge(frame, before)
                ):
                    elapsed = (time.monotonic_ns() - started) // 1_000_000
                    save(desktop, frame, f"{name}-{elapsed}ms")
                    observed.append(shift)

            return len(observed) == len(stages)

        try:
            with deadline("dock did not show all three gap frames"):
                desktop.until_frame(capture, trigger=lambda: drag(desktop, (600, 113), INSERT))
        except AssertionError as error:
            raise AssertionError(f"{error}; observed tile displacements: {observed}") from error

        pins_after = drop(desktop, config)
        assert pins_after[::2] == ["files", "dock-drag-anchor"], pins_after
        assert (apps / (pins_after[1] + ".desktop")).read_text() == entry.read_text()

    def pin_image():
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        icon_top = position - PITCH
        started = time.monotonic_ns()
        drag(desktop, (600, 113), INSERT)
        before = order(config)

        def image_ghost(frame):
            return (
                (marker(frame) or 0) >= position + PITCH - 1
                and pin_badge(frame, icon_top)
                and frame.pixel(59, icon_top + 3) == TERMINAL_COLORS[0]
                and sum(
                    frame.pixel(23, y) == TERMINAL_COLORS[0]
                    for y in range(icon_top - 2, icon_top + 39)
                )
                >= 35
            )

        with deadline("AppImage did not show a tile-sized ghost and pin badge"):
            opened = desktop.until_frame(image_ghost)

        elapsed = (time.monotonic_ns() - started) // 1_000_000
        save(desktop, opened, f"image-open-{elapsed}ms")

        after = drop(desktop, config)
        assert after[:1] == before[:1] and after[2:] == before[1:], after
        launcher = (apps / (after[1] + ".desktop")).read_text()
        assert str(image) in launcher, launcher
        icon_path = Path(re.search(r"(?m)^Icon=(.+)$", launcher)[1])
        assert icon_path.read_bytes() == artwork

        def terminal_visible(frame):
            colors = {
                frame.pixel(x, y) for x in range(24, 58) for y in range(icon_top + 2, icon_top + 27)
            }

            filled_edge = sum(
                frame.pixel(23, y) == TERMINAL_COLORS[0] for y in range(icon_top, icon_top + 37)
            )

            tile_middle = icon_top + 18
            backdrop = frame.pixel(18, tile_middle) != frame.pixel(6, tile_middle)

            return backdrop and filled_edge >= 33 and colors.issuperset(TERMINAL_COLORS)

        with deadline("the AppImage pin did not render its terminal artwork"):
            settled = desktop.until_frame(terminal_visible)

        save(desktop, settled, "settled")

        # A host binfmt handler can intercept the AppImage magic outside the sandbox.
        # The same embedded Foot binary runs directly once the padding is restored.
        with image.open("r+b") as executable:
            executable.seek(8)
            executable.write(bytes(3))

    def reject_file():
        before = order(config)
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        drag(desktop, (600, 113), (67, 157))
        desktop.pointer("move 67 157")
        frame = desktop.until_frame(lambda _: True)
        assert marker(frame) == position

        with deadline("grim did not capture the no-drop cursor"):
            captured = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

        save(desktop, captured, "invalid")
        frame = desktop.until_frame(
            lambda _: True, trigger=lambda: desktop.pointer("button left up")
        )
        assert marker(frame) == position
        assert order(config) == before

    with config_edit(desktop, pins):
        desktop.step("drag a desktop entry from Files and watch three dock gap frames")
        drag_from_files(desktop, folder, pin_entry)
        desktop.step("launch the pinned desktop entry")
        launch_pin(desktop, 180, rb'app_id=Some\("dock-drag-launch"\)')
        desktop.step("reject a text file dragged from Files")
        drag_from_files(desktop, invalid, reject_file)
        desktop.step("drag an AppImage from Files between pinned apps and launch it")
        drag_from_files(desktop, image_folder, pin_image)
        launch_pin(desktop, 180, rb'app_id=Some\("foot"\)')
        desktop.step("reorder a pinned app using the same dock gap")
        before = order(config)
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        drag(desktop, (42, 180), (66, 300))
        desktop.until_frame(lambda shot: 0 < (marker(shot) or 0) < position - 8)
        assert drop(desktop, config) == [before[0], *before[2:], before[1]]
        desktop.step("pin a desktop file dragged from Firefox")
        browser_pin(desktop, root, entry, config)


def browser_pin(desktop, root, entry, config):
    copied = root / "Browser Terminal.desktop"
    copied.write_bytes(entry.read_bytes())
    profile = root / "firefox"
    profile.mkdir()
    (profile / "downloads.json").write_text(
        json.dumps(
            {
                "list": [
                    {
                        "source": entry.as_uri(),
                        "target": str(copied),
                        "succeeded": True,
                    }
                ]
            }
        )
    )
    (profile / "user.js").write_text(
        'user_pref("browser.aboutwelcome.enabled", false);\n'
        'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        'user_pref("gfx.webrender.software", true);\n'
    )
    started = time.monotonic_ns()

    args = [
        "env",
        "MOZ_ENABLE_WAYLAND=1",
        "WAYLAND_DEBUG=client",
        "firefox",
        "--offline",
        "--no-remote",
        "--profile",
        profile,
        "about:downloads",
    ]

    log = root / "firefox-wayland.log"

    with log.open("wb") as stream, application(desktop, args, stderr=stream):
        with deadline("Firefox did not show the draggable launcher", seconds=12):
            first_map(desktop, rb'app_id=Some\("[^"]*(?i:firefox)[^"]*"\)', started)
            desktop.until_frame(lambda shot: shot.pixel(406, 165)[0] > 170)
            artifacts = Path("/workspace/.target")

        before = order(config)
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))

        try:
            with ExitStack() as stack, deadline("Firefox did not start a file drag"):
                requests = log_lines(log, stack)
                click(desktop, 225, 156)
                desktop.pointer(
                    "move 225 156",
                    "button left down",
                    "move 229 158",
                    "move 250 162",
                    "move 274 165",
                )
                next(line for line in requests if b".start_drag(" in line)

            desktop.pointer(f"move {INSERT[0]} {INSERT[1]}")

            with deadline("Firefox drag did not open a dock gap"):
                desktop.until_frame(lambda shot: (marker(shot) or 0) >= position + PITCH - 2)
        except AssertionError as error:
            if artifacts.is_dir():
                renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
                frame = desktop.until_frame(lambda _: True)
                (artifacts / f"dock-drag-{renderer}-browser.ppm").write_bytes(frame.ppm())

            messages = [
                line
                for line in log.read_text(errors="replace").splitlines()
                if any(kind in line for kind in ("start_drag", "wl_data_source", "wl_pointer"))
            ]
            raise AssertionError(f"{error}; Firefox drag requests: {messages[-25:]}") from error

        after = drop(desktop, config)
        assert after[:1] == before[:1] and after[2:] == before[1:], after
