"""Pin and unpin running apps through the rail context menu."""

import os
import re
import shutil
import socket
import time
from pathlib import Path

from apps import application
from directory_events import MOVED_TO, DirectoryEvents
from dock_drag_fixture import TERMINAL_COLORS, drag_from_files, order, panel_stopped
from files_cases import click
from files_fixture import APPIMAGE_RGB, fixture_appimages
from visuals import deadline, first_map, wm_event


TILE = (19, 212, 46, 46)
TILE_Y = 235
RUNNING_MARK = (1, 224, 4, 22)


def check_appimage_pin(desktop, image, position, *, sibling=False):
    mark = (1, position - 18, 4, 30)

    def artwork(frame, colors):
        tile = frame.crop(23, position - 25, 35, 38).data
        return all(bytes(color) * 4 in tile for color in colors)

    def pinned_artwork(frame):
        return artwork(frame, TERMINAL_COLORS)

    def save(frame, phase):
        path = Path("/workspace/.target")

        if path.is_dir():
            renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
            (path / f"dock-group-{renderer}-{phase}.ppm").write_bytes(
                frame.crop(0, 90, 83, 285).ppm()
            )

    with deadline("the idle AppImage pin did not show its saved artwork"):
        before = desktop.until_frame(pinned_artwork)

    idle = before.crop(*mark)
    save(before, "before" if sibling else "restart")

    def running(frame):
        return frame.crop(*mark).max_difference(idle) > 25

    def focused(frame):
        x, y = 2, position - 13
        before = idle.pixel(x - mark[0], y - mark[1])

        return max(abs(a - b) for a, b in zip(frame.pixel(x, y), before, strict=True)) > 25

    def launch_and_close():
        started = time.monotonic_ns()
        click(desktop, 44, position)
        first_map(desktop, rb'app_id=Some\("foot"\)', started)
        desktop.pointer("move 120 380")

        with deadline("the original AppImage pin never gained its running mark"):
            desktop.until_frame(focused)

        if sibling:
            desktop.step("switch to the sibling window and reactivate the original pin")

            with deadline("the original pin did not show focus leaving its window"):
                desktop.until_frame(
                    lambda frame: not focused(frame),
                    trigger=lambda: desktop.key("Alt+Tab"),
                )

            with deadline("clicking the original pin did not restore its focus"):
                desktop.until_frame(focused, trigger=lambda: click(desktop, 44, position))

            desktop.pointer("move 120 380")

        def running_artwork(frame):
            # Foot's translucent terminal appears darker lower on the rail.
            tile = frame.crop(23, position - 25, 35, 38).data
            pixels = list(zip(tile[::3], tile[1::3], tile[2::3]))
            screen = sum(r == g == b and 60 <= r <= 77 for r, g, b in pixels)
            prompt = sum(r >= 240 and 220 <= g <= 234 and 137 <= b <= 155 for r, g, b in pixels)

            return focused(frame) and screen >= 500 and prompt >= 30

        with deadline("the running AppImage pin did not show terminal artwork"):
            shot = desktop.until_frame(running_artwork)

        save(shot, "running" if sibling else "relaunched")

        with deadline("closing the last window did not restore the idle pin and its artwork"):
            closed = desktop.until_frame(
                lambda frame: not running(frame) and pinned_artwork(frame),
                trigger=lambda: desktop.key("Alt+F4"),
            )

        if sibling:
            save(closed, "closed")

    if not sibling:
        launch_and_close()
        return

    copy = image.parent.parent / "other" / image.name
    copy.parent.mkdir()
    shutil.copy2(image, copy)
    started = time.monotonic_ns()
    extra_mark = (1, 334, 4, 22)
    extra_idle = desktop.until_frame(lambda _: True).crop(*extra_mark)

    def extra_running(frame):
        return frame.crop(*extra_mark).max_difference(extra_idle) > 25

    with application(desktop, [str(copy), "-a", "dock-image-sibling"]):
        first_map(desktop, rb'app_id=Some\("dock-image-sibling"\)', started)

        with deadline("the same-named sibling AppImage did not get its own running tile"):
            shot = desktop.until_frame(extra_running)

        assert not running(shot)
        launch_and_close()
        desktop.until_frame(extra_running)

    desktop.until_frame(lambda frame: not extra_running(frame))


def menu_pin(desktop, config, *, running):
    baseline = desktop.until_frame(lambda _: True)
    sample = (94, 222, 130, 55)
    menu_fill = bytes((20, 22, 28)) * 8

    with deadline("the rail tile did not open its menu"):
        menu = desktop.until_frame(
            lambda frame: (
                menu_fill in frame.crop(*sample).data
                and frame.crop(*sample).max_difference(baseline.crop(*sample)) > 20
            ),
            trigger=lambda: click(desktop, 44, TILE_Y, "right"),
        )

    before = config.read_text()
    y = TILE_Y + (164 if running else 91)
    action = (132, y - 8, 24, 16)

    with deadline("the rail Pin or Unpin row did not react to hover"):
        desktop.until_frame(
            lambda frame: frame.crop(*action).max_difference(menu.crop(*action)) > 3,
            trigger=lambda: desktop.pointer(f"move 140 {y}"),
        )

    with (
        deadline("rail Pin or Unpin did not write the config"),
        DirectoryEvents(config.parent, MOVED_TO) as events,
    ):
        click(desktop, 140, y)
        next(name for name in events.names() if name == os.fsencode(config.name))

    def other_settings(text):
        return re.sub(r"(?m)^[ \t]*dock[ \t]*=.*$", "", text)

    assert other_settings(before) == other_settings(config.read_text())

    return order(config)


def dock_menu_pin(desktop, root, apps, config):
    before = order(config)
    empty = desktop.until_frame(lambda _: True).crop(*TILE)
    portable_pin(desktop, root, apps, config, before)

    desktop.step("pin an installed running app from its rail menu")
    started = time.monotonic_ns()
    installed = rb'app_id=Some\("dock-drag-running"\)'

    with application(desktop, ["foot", "-a", "dock-drag-running"]):
        first_map(desktop, installed, started)

        with deadline("the running installed app did not appear on the rail"):
            desktop.until_frame(lambda frame: frame.crop(*TILE).max_difference(empty) > 35)

        assert menu_pin(desktop, config, running=True) == [*before, "dock-drag-running"]

    desktop.step("restart the panel, relaunch the installed app and unpin it after exit")

    with panel_stopped(desktop):
        pass

    with deadline("the installed app did not relaunch from its pin"):
        idle = desktop.until_frame(lambda _: True).crop(*RUNNING_MARK)
        started = time.monotonic_ns()
        click(desktop, 44, TILE_Y)
        first_map(desktop, installed, started)
        desktop.until_frame(lambda frame: frame.crop(*RUNNING_MARK).max_difference(idle) > 25)

    with deadline("the installed app did not leave its pin after exit"):
        desktop.key("Alt+F4")
        desktop.until_frame(lambda frame: frame.crop(*RUNNING_MARK).max_difference(idle) <= 10)

    assert menu_pin(desktop, config, running=False) == before


def portable_pin(desktop, root, apps, config, before):
    executable = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    original = fixture_appimages(root / "Portable apps", executable=executable)
    image = original.with_name("Portable Menu.AppImage")
    original.rename(image)
    portable = rb'app_id=Some\("portable-menu"\)'

    def launch(trigger):
        started = time.monotonic_ns()
        trigger()

        with deadline("the original AppImage file did not run"):
            connection, _ = gate.accept()

            with connection:
                connection.sendall(b"1portable-menu")

            first_map(desktop, portable, started)

    def run_image(_):
        click(desktop, 600, 113)
        launch(lambda: desktop.key("Return"))

    def embedded_artwork(frame):
        return bytes(APPIMAGE_RGB) * 8 in frame.crop(*TILE).data

    with socket.socket(socket.AF_UNIX) as gate:
        gate.bind(str(root / "appimage-map.sock"))
        gate.listen()
        desktop.step("pin a running uninstalled AppImage from its rail menu")
        drag_from_files(desktop, image.parent, run_image)

        with deadline("the running AppImage did not show its embedded artwork on the rail"):
            desktop.until_frame(embedded_artwork)

        saved = menu_pin(desktop, config, running=True)
        assert saved[:-1] == before and saved[-1].startswith("stilra-pin-"), saved
        launcher = apps / (saved[-1] + ".desktop")
        entry = launcher.read_text()
        assert f'Exec="{image}"' in entry
        assert "StartupWMClass=portable-menu\n" in entry
        desktop.key("Alt+F4")

        # Pins created by dropping an AppImage can predate any observed window ID.
        launcher.write_text(entry.replace("StartupWMClass=portable-menu\n", ""))
        desktop.step("restart the panel and relaunch the portable AppImage from its pin")

        with panel_stopped(desktop):
            pass

        with deadline("the saved AppImage tile did not restore after restart"):
            idle = desktop.until_frame(embedded_artwork).crop(*RUNNING_MARK)

        launch(lambda: click(desktop, 44, TILE_Y))

        with deadline("the relaunched AppImage did not join its pinned tile"):
            desktop.until_frame(lambda frame: frame.crop(*RUNNING_MARK).max_difference(idle) > 25)

        desktop.step("unpin the portable app after its desktop launcher disappears")
        started = time.monotonic_ns()
        launcher.unlink()

        # A running AppImage can still supply its artwork after the desktop entry is gone.
        with deadline("the panel did not reload applications after the launcher was removed"):
            wm_event(
                desktop,
                rb"msg=applications reloaded",
                started,
                log=desktop.log.with_name("panel.log"),
            )

        assert menu_pin(desktop, config, running=True) == before
        desktop.key("Alt+F4")

        with deadline("the unpinned AppImage tile still showed a running window after close"):
            desktop.until_frame(lambda frame: frame.crop(*RUNNING_MARK).max_difference(idle) <= 10)
