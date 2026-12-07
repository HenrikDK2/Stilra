"""Verify the native Files picker request and result through real window input."""

import os
import subprocess
from contextlib import contextmanager

from files_drag_trash import click
from files_fixture import fixture_png


@contextmanager
def picker(desktop, folder, mode, name=""):
    argv = ["files", "--picker-v1", mode, folder, name, "0"]

    if mode in ("single", "multiple"):
        argv.extend(("PNG", "1", "png", "0", "0", "JPEG", "1", "jpeg", "0", "0"))

    env = dict(desktop.env, WM_FILES_TRACE="1")

    with subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
        try:
            desktop.mapped(rb'app_id=Some\("files"\)')

            def listed(path, count):
                entry = f"files-listed n={count} ".encode()
                path = b'path="' + os.fsencode(path) + b'"'

                for line in child.stderr:
                    if line.startswith(entry) and path in line:
                        break
                else:
                    raise AssertionError(f"Files did not list {path!r} with {count} items")

                for line in child.stderr:
                    if line.startswith(b"files-presented"):
                        return

                raise AssertionError("Files listing did not present")

            def result(*paths):
                expected = b"".join(os.fsencode(path) + b"\0" for path in paths)
                assert child.stdout.read() == expected
                assert child.wait() == 0

            yield listed, result
        finally:
            if child.poll() is None:
                child.terminate()


def files_picker(desktop):
    folder = desktop.home / "picker"
    empty = folder / "empty"
    empty.mkdir(parents=True)
    first = folder / "a.png"
    second = folder / "b.png"

    for path in (first, second):
        path.write_bytes(fixture_png())

    (folder / "ignored.txt").write_text("Excluded by type")

    desktop.step("navigate folders and select a single supported file")

    with picker(desktop, folder, "single") as (listed, result):
        listed(folder, 3)
        desktop.key("Tab", "Return", "Down", "Down", "Return", "Shift+Tab")
        desktop.key("Home", "Return")
        listed(empty, 0)
        desktop.key("Alt+Up")
        listed(folder, 1)
        desktop.key("Tab", "Return", "Up", "Return", "Shift+Tab")
        desktop.key("Home", "Return")
        listed(empty, 0)
        desktop.key("Alt+Up")
        listed(folder, 3)
        desktop.key("Home", "Down", "Shift+Down", "Return")
        result(second)

    desktop.step("return multiple files selected by keyboard")

    with picker(desktop, folder, "multiple") as (listed, result):
        listed(folder, 3)
        desktop.key("Home", "Down", "Shift+Down")
        frame = desktop.until_frame(lambda _: True)
        click(desktop, frame.width - 50, frame.height - 30)
        result(first, second)

    desktop.step("cancel a populated selection")

    with picker(desktop, folder, "multiple") as (listed, result):
        listed(folder, 3)
        desktop.key("End", "Escape")
        result()

    desktop.step("confirm the current destination folder")

    with picker(desktop, empty, "save-here") as (listed, result):
        listed(empty, 0)
        desktop.key("Alt+Up")
        listed(folder, 1)
        frame = desktop.until_frame(lambda _: True)
        click(desktop, frame.width - 50, frame.height - 30)
        result(folder)

    desktop.step("preserve the suggested native filename when saving")
    name = os.fsdecode(b"notes-\xff.txt")

    with picker(desktop, empty, "save-file", name) as (listed, result):
        listed(empty, 0)
        desktop.key("Return")
        result(empty / name)
