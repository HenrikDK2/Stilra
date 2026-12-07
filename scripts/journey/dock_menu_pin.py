"""Pin and unpin running apps through the rail context menu."""

import os
import re
import shutil
import socket
import time
from pathlib import Path

from apps import application
from directory_events import MOVED_TO, DirectoryEvents
from dock_drag_fixture import drag_from_files, order, panel_stopped
from files_cases import click
from files_fixture import APPIMAGE_RGB, fixture_appimages
from visuals import deadline, first_map, wm_event


TILE = (19, 212, 46, 46)
TILE_Y = 235
RUNNING_MARK = (1, 224, 4, 22)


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
