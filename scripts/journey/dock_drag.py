"""Drag real file and browser offers onto the panel at fractional scale."""

import json
import re
import shutil
import time
from contextlib import ExitStack
from pathlib import Path

from apps import application
from dock_drag_fixture import (
    INSERT,
    TERMINAL_COLORS,
    calendar_art,
    drag,
    drag_from_files,
    drop,
    marker,
    order,
    panel_stopped,
    pin_badge,
    system_panel,
    terminal_art,
)
from dock_menu_pin import check_appimage_pin, dock_menu_pin
from files_cases import click
from files_fixture import executable_appimage
from frame_pixels import Frame
from session_io import log_lines
from visuals import config_edit, deadline, first_map, replace_wallpaper


RAIL = (0, 88, 83, 232)
PITCH = 55


def save(desktop, frame, name):
    artifacts = Path("/workspace/.target")

    if artifacts.is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        (artifacts / f"dock-drag-{renderer}-{name}.ppm").write_bytes(frame.crop(*RAIL).ppm())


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
    (apps / "dock-drag-running.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=Running Terminal\n"
        "Exec=foot -a dock-drag-running\nStartupWMClass=dock-drag-running\n"
        f"Icon={icon}\n"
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
        text = text.replace("dock = files", "dock = files dock-drag-anchor dock-drag-absent")
        text = re.sub(r"(?m)^(\s*outline-active\s*=).*$", r"\1 @default", text)

        if re.search(r"(?m)^screenshare\s*\{", text):
            text = re.sub(r"(?m)^(\s*direct\s*=).*$", r"\1 allow", text)
        else:
            text += "\nscreenshare {\n direct = allow\n}\n"

        return replace_wallpaper(text, f"path = {wallpaper}\nmode = fill")

    def pin_entry(requests):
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
                desktop.until_frame(
                    capture, trigger=lambda: drag(desktop, (600, 113), INSERT, requests=requests)
                )
        except AssertionError as error:
            raise AssertionError(f"{error}; observed tile displacements: {observed}") from error

        pins_after = drop(desktop, config)
        assert pins_after[::2] == ["files", "dock-drag-anchor"], pins_after
        assert pins_after[3:] == ["dock-drag-absent"], pins_after
        assert (apps / (pins_after[1] + ".desktop")).read_text() == entry.read_text()

    def pin_image(requests):
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        icon_top = position - PITCH
        started = time.monotonic_ns()
        drag(desktop, (600, 113), INSERT, requests=requests)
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

    def reject_file(requests):
        before = order(config)
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        drag(desktop, (600, 113), (67, 157), requests=requests)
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
        dock_menu_pin(desktop, root, apps, config)
        desktop.step("drag a desktop entry from Files and watch three dock gap frames")
        drag_from_files(desktop, folder, pin_entry)
        desktop.step("launch the pinned desktop entry")
        launch_pin(desktop, 180, rb'app_id=Some\("dock-drag-launch"\)')
        desktop.step("reject a text file dragged from Files")
        drag_from_files(desktop, invalid, reject_file)
        desktop.step("drag an AppImage from Files between pinned apps and launch it")
        drag_from_files(desktop, image_folder, pin_image)
        launcher_path = apps / (order(config)[1] + ".desktop")
        launcher_bytes = launcher_path.read_bytes()
        check_appimage_pin(desktop, image, 180, sibling=True)
        desktop.step("reorder a pinned app by dropping into blank rail space after the last tile")
        before = order(config)
        position = marker(desktop.until_frame(lambda shot: marker(shot) is not None))
        drag(desktop, (42, 180), (66, 338))
        desktop.until_frame(lambda shot: 0 < (marker(shot) or 0) < position - 8)
        assert drop(desktop, config) == [before[0], *before[2:], before[1]]
        desktop.step("restart the panel and launch the reordered final pin")

        with panel_stopped(desktop):
            pass

        assert launcher_path.read_bytes() == launcher_bytes
        assert order(config)[-1] + ".desktop" == launcher_path.name
        check_appimage_pin(desktop, image, 290)
        redirected_pin(desktop, root, config)
        desktop.step("pin a desktop file dragged from Firefox")
        browser_pin(desktop, root, entry, config)


def redirected_pin(desktop, root, config):
    desktop.step("drop a running app after the last pin and seed the first XDG config")
    source = root / "system.conf"
    source_text = config.read_text() + "\n# Installed config stays intact on the first pin write\n"
    source.write_text(source_text)
    source.chmod(0o444)
    xdg = root / "xdg"
    target = xdg / "stilra/config"
    target.parent.mkdir(parents=True)
    app = rb'app_id=Some\("dock-drag-running"\)'

    with panel_stopped(desktop):
        with system_panel(desktop, source, xdg):
            assert not target.exists(), "panel seeded the XDG config before the first write"
            pin_running(desktop, source, target)
            assert source.read_text() == source_text, "pin drop modified the system config"

        desktop.step("restart the panel from the system config and launch the redirected pin")

        with system_panel(desktop, source, xdg):
            launch_pin(desktop, 345, app)


def pin_running(desktop, source, target):
    app = rb'app_id=Some\("dock-drag-running"\)'
    tile = (19, 324, 45, 43)
    empty = desktop.until_frame(lambda _: True).crop(*tile)
    started = time.monotonic_ns()
    before = order(source)

    with application(desktop, ["foot", "-a", "dock-drag-running"]):
        first_map(desktop, app, started)

        with deadline("running terminal did not get a dock tile"):
            desktop.until_frame(lambda frame: frame.crop(*tile).max_difference(empty) > 40)

        drag(desktop, (42, 345), (66, 393))
        assert drop(desktop, target, source=source) == [*before, "dock-drag-running"]


def download_selected(frame):
    # Firefox paints a lavender selection behind the downloaded launcher.
    samples = (frame.pixel(x, 156) for x in (132, 145, 158))
    return all(blue - red >= 10 and red - green >= 8 for red, green, blue in samples)


def pointer_button(line, state):
    event = rb"\bwl_pointer#\d+\.button\([^)]*, 272, " + str(state).encode() + rb"\)"
    return b"discarded" not in line and re.search(event, line)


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
                next(line for line in requests if pointer_button(line, 0))
                desktop.until_frame(download_selected)
                desktop.pointer("button left down")
                next(line for line in requests if pointer_button(line, 1))
                desktop.pointer("move 229 158", "move 250 162", "move 274 165")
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
