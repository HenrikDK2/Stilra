"""Compress a file, a folder and a selection through the Files context menu.

Files starts with the PATH the installed package gives it (`JOURNEY_FILES_RUNTIME`, the
wrapper's runtime inputs) and the default `archiver = bsdtar`, so a package that ships no
archiver greys Compress out and these checks fail.
"""

import shutil
import subprocess
import time
from pathlib import Path
from types import SimpleNamespace

from captures import capture, scale, scaled_variant
from files_drag_trash import click
from files_feedback import assert_cursor, cursor_capture
from files_launch import file_window
from visuals import deadline

BASE = 1.15


# The runner sets the output scale after this module is imported, so geometry is read
# per call rather than frozen at import.


def factor():
    return scale() / BASE


def first_row():
    """Pointer point on the first list row."""
    return round(600 * factor()), round(113 * factor())


def pitch():
    return round(48 * factor())


def runtime_bin(desktop):
    runtime = desktop.env.get("JOURNEY_FILES_RUNTIME")
    assert runtime, "JOURNEY_FILES_RUNTIME names the installed Files package runtime"

    return Path(runtime) / "bin"


def members(archive, bsdtar):
    listing = subprocess.run([bsdtar, "-tf", archive], check=True, capture_output=True, text=True)

    return sorted(line.removeprefix("./").rstrip("/") for line in listing.stdout.splitlines())


def click_at(desktop, x, y):
    desktop.pointer(f"move {round(x)} {round(y)}", "button left down", "button left up")
    time.sleep(0.5)


def card_point(x, y):
    """A dialog-relative point in logical px, as frame pixels.

    Read the scale per call: the runner sets it after this module is imported.
    """
    factor = scale()
    # Measured card origin; the shared modal is 432 x 212 logical px.
    left, top = (890, 448) if factor > 1.1 else (900, 460)

    return left + x * factor, top + y * factor


def assert_menu_matches_trigger(trace):
    """The open format list has exactly the trigger's left edge and width."""
    line = trace(b"files-compress-menu").decode()
    fields = dict(part.split("=") for part in line.split()[1:])
    assert (fields["x"], fields["width"]) == (fields["trigger-x"], fields["trigger-width"]), line


def choose_format(desktop, trace, slot):
    """Open the suffix dropdown with the pointer and click the format in `slot`."""
    # The suffix trigger is the last 96 px of the name row (content top 52, row at +32).
    click_at(desktop, *card_point(360, 100))
    assert_menu_matches_trigger(trace)
    click_at(desktop, *card_point(360, 134.5 + 21 * slot))


def compress(
    desktop, trace, folder, row, expected, bsdtar, name, states=(), cancel=False, pick=None
):
    """Open the menu on a row, check Compress is drawn enabled, activate it, create the archive."""
    x, y = first_row()[0], first_row()[1] + pitch() * row
    bounds = tuple(round(v * factor()) for v in (12, 14, 312, 180))
    bounds = (x + bounds[0], y + bounds[1], bounds[2], bounds[3])
    baseline = desktop.until_frame(lambda _: True).crop(*bounds)
    click(desktop, x, y, "right")
    line = trace(b"files-menu-ready")
    height = int(line.split(b"height=")[1].split()[0])
    # Compress is the last row; the menu opens at the pointer with 8px padding and 32px rows.
    last = (x + round(60 * factor()), y + round((height - 16) * scale()))
    desktop.until_frame(lambda frame: frame.crop(*bounds).max_difference(baseline) > 20)
    zone = (
        last[0] - round(40 * factor()),
        last[1] - round(12 * factor()),
        round(80 * factor()),
        round(24 * factor()),
    )
    before = desktop.until_frame(lambda _: True).crop(*zone)

    if scaled_variant():
        # The hover check is measured at 1.15; scale captures walk the menu with the keyboard.
        before = set(folder.iterdir())
        menu = desktop.until_frame(lambda _: True).crop(*bounds)
        desktop.key(*["Down"] * 10)
        desktop.key("Return")
        trace(b"files-compress-dialog")
    else:
        with deadline(f"Compress was not drawn enabled at {last}"):
            desktop.until_frame(
                lambda frame: frame.crop(*zone).max_difference(before) > 3,
                trigger=lambda: desktop.pointer(f"move {last[0]} {last[1]}"),
            )

        assert_cursor(desktop, "pointer")

        before = set(folder.iterdir())
        menu = desktop.until_frame(lambda _: True).crop(*bounds)
        desktop.pointer("button left down", "button left up")
        trace(b"files-compress-dialog")

    opened = desktop.until_frame(lambda frame: frame.crop(*bounds).max_difference(menu) > 20)

    for state, keys, text in states:
        for key in keys:
            desktop.key(key)

        if text:
            desktop.text(text)

        if state == "dropdown-open":
            assert_menu_matches_trigger(trace)

        # Frames lag input by one repaint; let the last one land before capturing.
        time.sleep(0.5)
        capture(desktop.until_frame(lambda _: True), state)

    if cancel:
        desktop.key("Escape")
        assert set(folder.iterdir()) == before, "cancelled dialog created an archive"
        return

    if pick is not None:
        pick(desktop)

    desktop.key("Return")
    trace(b"files-op-done kind=compress status=ok")
    created = set(folder.iterdir()) - before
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
    config.write_text("files {\n folders-first = yes\n}\nanimations = off\n")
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
        trace(b"files-idle")
        compress(
            desktop, trace, folder, 0, ["d", "d/inner.txt"], bsdtar, "d.zip", (("default", (), ""),)
        )
        desktop.step("compress a selection of a folder and a file")
        x, y = first_row()
        desktop.pointer(f"move {x} {y}", "button left down", "button left up")
        desktop.key("Shift+Down")
        compress(desktop, trace, folder, 1, ["a.txt", "d", "d/inner.txt"], bsdtar, "Compress.zip")
        desktop.step("compress one file")
        desktop.pointer(f"move {x} {y + pitch()}", "button left down", "button left up")
        compress(desktop, trace, folder, 1, ["a.txt"], bsdtar, "a.zip")
        desktop.step("compress a folder whose archive name is taken")
        compress(
            desktop,
            trace,
            folder,
            0,
            ["d", "d/inner.txt"],
            bsdtar,
            "d (2).zip",
            (("conflict", (), ""),),
        )
        desktop.step("pick tar.gz from the suffix dropdown and check the archive type")
        compress(
            desktop,
            trace,
            folder,
            1,
            ["a.txt"],
            bsdtar,
            "a.tar.gz",
            pick=lambda desktop: choose_format(desktop, trace, 1),
        )
        magic = (folder / "a.tar.gz").read_bytes()[:2]
        assert magic == b"\x1f\x8b", "tar.gz holds gzip data"
        desktop.step("walk every format with the keyboard, long and empty names, then cancel")
        long_name = "-a-very-long-archive-name-that-needs-the-whole-field-and-more"
        states = (
            ("focus-suffix", ("Tab",), ""),
            ("dropdown-open", ("Down",), ""),
            ("format-tar-xz", ("Down",), ""),
            ("format-tar", ("Down",), ""),
            ("format-zip", ("Down",), ""),
            ("format-tar-gz", ("Down",), ""),
            ("focus-cancel", ("Escape", "Tab"), ""),
            ("focus-create", ("Tab",), ""),
            ("name-long", ("shift+Tab", "shift+Tab", "shift+Tab"), long_name),
            ("name-empty", ("ctrl+a", "BackSpace"), ""),
        )
        compress(desktop, trace, folder, 0, [], bsdtar, "", states, cancel=True)

    from files_transitions import (
        dropdown_ease,
        navigation_ease,
        press_ease,
        properties_ease,
        size_fade,
    )

    eased = desktop.home / "Ease"
    (eased / "d").mkdir(parents=True)
    config.write_text("files {\n folders-first = yes\n}\n")

    with file_window(desktop, eased, env, config, ready=(b"files-archiver ok",)) as (
        process,
        trace,
        listed,
    ):
        desktop.step("press the Compress button and see in-between frames")
        trace(b"files-idle")
        compress(
            desktop,
            trace,
            eased,
            0,
            ["d"],
            bsdtar,
            "d.zip",
            pick=lambda desktop: (press_ease(desktop), dropdown_ease(desktop)),
        )
        desktop.step("toggle a Properties checkbox and see it ease")
        properties_ease(desktop, trace, first_row()[1])
        desktop.step("see a new file's size fade in")
        size_fade(desktop, eased)
        desktop.step("see the sidebar selection and Back button ease after going up")
        navigation_ease(desktop)

    return SimpleNamespace(folder=folder)
