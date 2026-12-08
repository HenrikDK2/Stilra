"""Compress a file, a folder and a selection through the Files context menu.

Files starts with the PATH the installed package gives it (`JOURNEY_FILES_RUNTIME`, the
wrapper's runtime inputs) and the default `archiver = bsdtar`, so a package that ships no
archiver greys Compress out and these checks fail.
"""

import shutil
import subprocess
from pathlib import Path
from types import SimpleNamespace

from files_drag_trash import FOCUS, click
from files_fixture import fixture_theme
from files_feedback import assert_cursor, cursor_capture
from files_launch import file_window
from visuals import deadline

ROW = (600, 113)
PITCH = 48
SCALE = 1.15


def runtime_bin(desktop):
    runtime = desktop.env.get("JOURNEY_FILES_RUNTIME")
    assert runtime, "JOURNEY_FILES_RUNTIME names the installed Files package runtime"

    return Path(runtime) / "bin"


def members(archive, bsdtar):
    listing = subprocess.run([bsdtar, "-tf", archive], check=True, capture_output=True, text=True)

    return sorted(line.removeprefix("./").rstrip("/") for line in listing.stdout.splitlines())


def compress(desktop, trace, folder, row, expected, bsdtar, name):
    """Open the menu on a row, check Compress is drawn enabled, activate it, create the archive."""
    x, y = ROW[0], ROW[1] + PITCH * row
    bounds = (x + 12, y + 14, 312, 180)
    baseline = desktop.until_frame(lambda _: True).crop(*bounds)
    click(desktop, x, y, "right")
    line = trace(b"files-menu-ready")
    height = int(line.split(b"height=")[1].split()[0])
    # Compress is the last row; the menu opens at the pointer with 8px padding and 32px rows.
    last = (x + 60, y + round((height - 16) * SCALE))
    desktop.until_frame(lambda frame: frame.crop(*bounds).max_difference(baseline) > 20)
    before = desktop.until_frame(lambda _: True).crop(last[0] - 40, last[1] - 12, 80, 24)

    with deadline(f"Compress was not drawn enabled at {last}"):
        desktop.until_frame(
            lambda frame: frame.crop(last[0] - 40, last[1] - 12, 80, 24).max_difference(before) > 3,
            trigger=lambda: desktop.pointer(f"move {last[0]} {last[1]}"),
        )

    assert_cursor(desktop, "pointer")

    before = set(folder.glob("*.zip"))
    desktop.pointer("button left down", "button left up")
    trace(b"files-compress-dialog")
    desktop.key("Return")
    trace(b"files-op-done kind=compress status=ok")
    created = set(folder.glob("*.zip")) - before
    assert len(created) == 1, f"compress created {sorted(created)}"
    (archive,) = created
    assert archive.name == name, f"archive named {archive.name}, expected {name}"
    found = members(archive, bsdtar)
    assert found == expected, f"{archive} holds {found}, expected {expected}"


@cursor_capture
def exercise(desktop):
    bsdtar = runtime_bin(desktop) / "bsdtar"
    assert bsdtar.exists(), "the installed Files package runtime provides bsdtar"
    folder = desktop.home / "Compress"
    (folder / "d").mkdir(parents=True)
    (folder / "d/inner.txt").write_text("inner\n")
    (folder / "a.txt").write_text("a\n")
    (folder / "b.txt").write_text("b\n")
    config = desktop.home / "files-compress.conf"
    config.write_text("files {\n folders-first = yes\n}\n" + fixture_theme(FOCUS))
    marker = desktop.home / "archiver-ready"
    # Only the launcher and the installed package's runtime inputs are on Files' PATH.
    launcher = desktop.home / "files-launcher"
    launcher.mkdir()
    (launcher / "files").symlink_to(shutil.which("files", path=desktop.env["PATH"]))
    env = dict(
        desktop.env,
        PATH=f"{launcher}:{runtime_bin(desktop)}",
        WM_FILES_TRACE="1",
        WM_FILES_TRACE_ARCHIVER_READY=str(marker),
    )
    env.pop("WM_TEST_ANIMATIONS", None)

    with file_window(desktop, folder, env, config, ready=(b"files-archiver ok",)) as (
        process,
        trace,
        listed,
    ):
        desktop.step("compress a folder")
        compress(desktop, trace, folder, 0, ["d", "d/inner.txt"], bsdtar, "d.zip")
        desktop.step("compress a selection of a folder and a file")
        desktop.pointer(f"move {ROW[0]} {ROW[1]}", "button left down", "button left up")
        desktop.key("Shift+Down")
        compress(
            desktop, trace, folder, 1, ["a.txt", "d", "d/inner.txt"], bsdtar, "Compress.zip"
        )
        desktop.step("compress one file")
        desktop.pointer(f"move {ROW[0]} {ROW[1] + PITCH}", "button left down", "button left up")
        compress(desktop, trace, folder, 1, ["a.txt"], bsdtar, "a.txt.zip")

    return SimpleNamespace(folder=folder)
