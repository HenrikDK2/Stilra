"""Verify Files launches scripts, AppImages and a terminal."""

import os

from directory_events import CREATE, DirectoryEvents
from launch_survival import launched_foot


def run_files(desktop, folder, listed, trace):
    image = folder / "A.AppImage"
    script = folder / "B.sh"
    image.write_text("#!/bin/sh\n: > .image-ran\n")
    image.chmod(0o600)
    script.write_text("#!/bin/sh\n: > .script-ran\n")
    script.chmod(0o700)
    desktop.key("Home", "Return")
    listed(folder)

    desktop.step("double-click an executable script and run an AppImage from its menu")

    def wait_for_marker(events, marker):
        assert os.fsencode(marker.name) in events.names(timeout=5), marker

    with DirectoryEvents(folder, CREATE) as events:
        desktop.pointer(
            "move 600 147",
            "button left down",
            "button left up",
            "button left down",
            "button left up",
        )
        wait_for_marker(events, folder / ".script-ran")
        desktop.pointer("move 600 113", "button right down", "button right up")
        trace(b"files-menu-ready")
        desktop.key("Return")
        wait_for_marker(events, folder / ".image-ran")
        trace(b"files-keyboard-main")

    assert image.stat().st_mode & 0o777 == 0o700
    script.unlink()
    image.unlink()


def install_run_app(home):
    launches = home / "04-Launch"
    launches.mkdir()
    script = launches / "Run foot"
    script.write_text("#!/bin/sh\nexec foot -a files-launch-survivor\n")
    script.chmod(0o700)


def keep_run_app(desktop, open_folder, listed, process):
    desktop.step("run foot from Files and close Files")
    folder = desktop.home / "04-Launch"
    open_folder(desktop, folder, listed, row=4)

    with launched_foot(desktop, "files-launch-survivor", lambda: desktop.key("Home", "Return")):
        desktop.key("Super+Shift+2", "Ctrl+w")
        assert process.wait(timeout=5) == 0
        desktop.key("Super+2")

    desktop.key("Super+1")
