"""Verify the native Files picker request and result through real window input."""

import os
import subprocess
from contextlib import contextmanager

from captures import capture
from files_drag_trash import click
from files_feedback import assert_cursor, cursor_capture, hover_and_cancel
from files_fixture import fixture_png
from files_modal import above, buttons, centre_fill, modal_card
from shell_cases import changed
from visuals import deadline


@contextmanager
def picker(desktop, folder, mode, *, animations="off", name=""):
    argv = ["files", "--picker-v1", mode, folder, name, "0"]

    if mode in ("single", "multiple"):
        argv.extend(("PNG", "1", "png", "0", "0", "JPEG", "1", "jpeg", "0", "0"))

    env = dict(desktop.env, WM_FILES_TRACE="1", WM_TEST_ANIMATIONS=animations)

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

            def painted(count):
                entry = f"files-frame n={count} ".encode()

                with deadline(f"Files did not paint the {count} filtered rows"):
                    assert any(line.startswith(entry) for line in child.stderr)

            def result(*paths):
                expected = b"".join(os.fsencode(path) + b"\0" for path in paths)
                assert child.stdout.read() == expected
                assert child.wait() == 0

            yield listed, result, painted
        finally:
            if child.poll() is None:
                child.kill()


@cursor_capture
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

    with picker(desktop, folder, "single", animations="on") as (listed, result, painted):
        listed(folder, 3)
        desktop.step("see disabled navigation and cancel an armed Up button")
        up = (198, 30)
        up_bounds = (up[0] - 6, up[1] - 6, 12, 12)
        idle = desktop.until_frame(lambda _: True)
        hover_and_cancel(desktop, up, (165, 100), idle=idle)

        for x in (116, 157):
            desktop.until_frame(
                lambda frame: frame.crop(*up_bounds).max_difference(idle.crop(*up_bounds)) <= 2,
                trigger=lambda: desktop.pointer(f"move {x} 30"),
            )
            assert_cursor(desktop, "default")
            desktop.until_frame(
                lambda frame: frame.crop(*up_bounds).max_difference(idle.crop(*up_bounds)) > 3,
                trigger=lambda: desktop.pointer(f"move {up[0]} {up[1]}"),
            )

        desktop.step("see the file type filter button respond to pointer input")
        # The type dropdown trails Cancel and narrows toward its right edge when a
        # shorter type is chosen; Cancel and the primary keep the Modal
        # minimum widths (88 and 124 px logical), so probe just inside that edge.
        filter_button = (idle.width - 300, idle.height - 30)
        hover_and_cancel(desktop, filter_button, (165, 100))
        desktop.step("cancel a press on every file type and then choose JPEG")
        filter_rows = [(filter_button[0], idle.height - offset) for offset in (116, 92, 68)]
        menu_area = (filter_button[0] - 8, idle.height - 126, 16, 68)
        baseline = desktop.until_frame(lambda _: True).crop(*menu_area)
        click(desktop, *filter_button)
        changed(desktop, menu_area, baseline)

        for point in filter_rows:
            hover_and_cancel(desktop, point, (165, 100))

        click(desktop, *filter_rows[-1])
        desktop.key("Home", "Return")
        listed(empty, 0)
        hover_and_cancel(desktop, (116, 30), (165, 100))
        click(desktop, 116, 30)
        listed(folder, 1)
        hover_and_cancel(desktop, (157, 30), (165, 100))
        click(desktop, 157, 30)
        listed(empty, 0)
        click(desktop, *up)
        listed(folder, 1)
        desktop.step("switch the file filter to PNG with the keyboard")
        jpeg = desktop.until_frame(lambda _: True)
        desktop.key("Tab", "Return")

        with deadline("keyboard focus did not open the file type filter"):
            changed(desktop, menu_area, jpeg.crop(*menu_area))

        desktop.key("Up", "Return")
        painted(3)

        desktop.key("Shift+Tab", "Home", "Return")

        with deadline("the empty folder did not open from the filtered list"):
            listed(empty, 0)

        desktop.key("Alt+Up")
        listed(folder, 3)
        desktop.key("Home", "Down", "Shift+Down", "Return")
        result(second)

    desktop.step("return multiple files selected by keyboard")

    with picker(desktop, folder, "multiple") as (listed, result, _):
        listed(folder, 3)
        frame = desktop.until_frame(lambda _: True)
        x, y = accept = (frame.width - 50, frame.height - 30)
        bounds = (x - 6, y - 6, 12, 12)
        disabled = frame.crop(*bounds)
        desktop.pointer(f"move {x} {y}", "button left down")
        assert_cursor(desktop, "default")
        desktop.pointer("button left up", f"move {x} {y - 60}")
        desktop.golden(bounds, disabled, tolerance=0)
        enabled = desktop.until_frame(
            lambda shot: shot.crop(*bounds).max_difference(disabled) > 6,
            trigger=lambda: desktop.key("Home", "Down", "Shift+Down"),
        )
        hover_and_cancel(
            desktop, accept, (frame.width - 15, frame.height - 90), bounds, idle=enabled
        )
        click(desktop, *accept)
        result(first, second)

    desktop.step("cancel a populated selection")

    with picker(desktop, folder, "multiple") as (listed, result, _):
        listed(folder, 3)
        desktop.key("End")
        frame = desktop.until_frame(lambda _: True)
        cancel = (frame.width - 172, frame.height - 30)
        hover_and_cancel(desktop, cancel, (frame.width - 15, frame.height - 90))
        click(desktop, *cancel)
        result()

    desktop.step("confirm the current destination folder")

    with picker(desktop, empty, "save-here") as (listed, result, _):
        listed(empty, 0)
        desktop.key("Alt+Up")
        listed(folder, 1)
        frame = desktop.until_frame(lambda _: True)
        click(desktop, frame.width - 50, frame.height - 30)
        result(folder)

    desktop.step("preserve the suggested native filename when saving")
    name = os.fsdecode(b"notes-\xff.txt")

    with picker(desktop, empty, "save-file", name=name) as (listed, result, _):
        listed(empty, 0)
        desktop.key("Return")
        result(empty / name)

    desktop.step("cancel and then accept a Files replace confirmation")

    with picker(desktop, folder, "save-file", name=first.name) as (listed, result, _):
        listed(folder, 4)
        frame = desktop.until_frame(lambda _: True)
        area = (frame.width // 2, frame.height // 2 + 20, 200, 36)
        before = frame.crop(*area)

        def confirm_replace():
            with deadline("Files replace confirmation did not appear"):
                return desktop.until_frame(
                    lambda shot: shot.crop(*area).max_difference(before) > 40,
                    trigger=lambda: desktop.key("Return"),
                )

        confirm = confirm_replace()
        capture(confirm, "dialog-picker-replace")
        # No glass layer here: the card paints opaque, so match its own fill.
        card = modal_card(confirm, centre_fill(confirm))
        assert card, "the replace confirmation is the shared frosted modal"
        cancel, accept = buttons(card, ["Cancel", "Replace"])
        away = above(card)
        hover_and_cancel(desktop, cancel, away, idle=confirm)
        click(desktop, *cancel)
        assert first.read_bytes() == fixture_png()
        desktop.golden(area, before, tolerance=2)
        hover_and_cancel(desktop, accept, away, idle=confirm_replace())
        click(desktop, *accept)
        result(first)
