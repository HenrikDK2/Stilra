"""Drive the standalone screenshot editor with the private desktop's input."""

import re
import shutil
import subprocess
import time
from contextlib import ExitStack, closing, contextmanager
from itertools import islice
from pathlib import Path

from frame_pixels import Frame
from files_drag_trash import click as files_click
from files_launch import file_window
from pointer_feedback import (
    allow_cursor_capture,
    check_button_feedback,
    check_save_as_feedback,
)
from screenshot_annotations import annotations, drag, live_chip
from screenshot_destination import (
    assert_save_as_state,
    blocked_destination,
    click,
    confirm_directory,
    crop_for_review,
    dimensions,
    exported,
    files_listed,
    rail_click,
    rail_point,
    save_without_files,
    screenshot_process,
    screenshot_result,
)
from session_io import log_lines, recorded_frames
from visuals import config_edit, deadline, first_map


@contextmanager
def editor(desktop, *, check_live=False, ready=True, start=None):
    with ExitStack() as stack:
        prior = desktop.log.read_bytes().count(b"\n")
        rows = islice(log_lines(desktop.log, stack), prior, None)
        modes = (775, 1010, 230, 29)

        if desktop.shot:
            if desktop.shot.state == "unified":
                modes = (666, 955, 500, 60)
            elif desktop.shot.state == "unified-narrow":
                modes = (186, 595, 500, 60)

            modes = desktop.shot.rect(modes)

        idle = desktop.until_frame(lambda _: True).crop(*modes)
        frames = (
            stack.enter_context(closing(recorded_frames(desktop.frames))) if check_live else None
        )

        if start is None:
            desktop.key("Print")
        else:
            start()

        for row in rows:
            if b"msg=first map" not in row:
                continue

            assert b'namespace="wm-share"' not in row, row

            if b'namespace="screenshot"' in row:
                client = re.search(rb"InnerClientId \{[^}]+\}", row)[0]
                break

        if ready and frames is None:
            desktop.region(modes, lambda frame: frame.max_difference(idle) > 24)
        elif ready:
            for frame in map(Frame.parse, frames):
                assert not live_chip(frame.crop(3, 520, 70, 260)), "Print showed the LIVE chip"

                if frame.crop(*modes).max_difference(idle) > 24:
                    break

        yield

        for row in rows:
            assert b'namespace="wm-share"' not in row or b"msg=first map" not in row, row

            if client in row and b"msg=client disconnected" in row:
                break


def capture_region(desktop):
    drag(desktop, 230, 230, 690, 480)
    desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))
    desktop.region((641, 1010, 28, 24), lambda frame: max(frame.data) > 160)


def first_drags(desktop, folder, size):
    desktop.step("send first press and drag immediately after each screenshot map")

    for _ in range(8):
        desktop.pointer("move 230 230")

        with editor(desktop, ready=False), exported(folder, size):
            desktop.pointer("button left down", "move 690 480", "button left up")
            desktop.key("Ctrl+s")

    desktop.step("screenshot hover works on map under a stationary pointer")
    label = (*rail_point(573, 432), 153, 32)
    desktop.pointer("move 230 230")

    with editor(desktop):
        neutral = desktop.until_frame(lambda _: True).crop(*label)
        desktop.key("Escape")

    desktop.pointer("move %d %d" % rail_point(639, 492))

    with editor(desktop):
        desktop.region(label, lambda frame: frame.max_difference(neutral) > 32)
        desktop.key("Escape")


def drag_over_open_menu(desktop, folder, size):
    desktop.step("first drag after Print draws a region while a Files context menu is open")
    env = desktop.env | {"WM_FILES_TRACE": "1"}

    with file_window(desktop, folder.parent, env) as (_, trace, _):
        # Blank pane below the one-item fixture folder, as in the folder background menu journey.
        files_click(desktop, 700, 950, "right")

        with deadline("Files context menu did not open"):
            trace(b"files-menu-ready", b"child=false")

        desktop.pointer("move 230 230")

        # The menu popup still holds its grab when the overlay maps.
        with editor(desktop), exported(folder, size):
            desktop.pointer("button left down", "move 690 480", "button left up")
            desktop.key("Ctrl+s")


def activation_during_overlay(desktop, folder, size):
    desktop.step("another client's activation request cannot take focus from the overlay")
    flow = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    argv = [flow, "proto-activate-deferred"]

    with subprocess.Popen(
        argv, env=desktop.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as client:
        try:
            with deadline("activation client got no token"):
                assert client.stdout.readline().strip() == "token ready"

            desktop.pointer("move 230 230")

            with editor(desktop), exported(folder, size):
                # The token was issued while the client had focus; redeem it under the overlay.
                client.stdin.write("go\n")
                client.stdin.flush()

                with deadline("wm did not process the activation request"):
                    assert client.stdout.readline().strip() == "activated"

                desktop.pointer("button left down", "move 690 480", "button left up")
                desktop.key("Ctrl+s")

            with deadline("keyboard did not return after the overlay closed"):
                assert client.stdout.readline().strip() == "keyboard kept"
        finally:
            client.terminate()


def exercise_editor(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    # Fractional-scale projection rounds the two drag edges separately.
    region_size = (460, 251)
    first_drags(desktop, folder, region_size)
    drag_over_open_menu(desktop, folder, region_size)
    activation_during_overlay(desktop, folder, region_size)
    desktop.step("Print opens the editor without showing the LIVE chip")

    desktop.pointer("move 100 150")

    with editor(desktop, check_live=True):
        desktop.step("click Copy and close the screenshot surface")
        capture_region(desktop)
        rail_click(desktop, 639)

    desktop.step("paste the PNG after close and compare it with a saved copy")
    copied = desktop.run("wl-paste", "--type", "image/png")
    assert desktop.run("wl-paste", "--type", "image/png") == copied, "second paste differs"

    with editor(desktop):
        capture_region(desktop)

        desktop.step("click Save, verify PNG in configured folder, and close editor")
        assert_save_as_state(desktop, enabled=True)
        crop_for_review(desktop, "direct-save", (0, 0, 1920, 1080))
        log_position = desktop.log.stat().st_size

        with exported(folder, region_size, expected_bytes=copied, review=(desktop, "direct")):
            rail_click(desktop, 700)

    screenshot_result(desktop, "direct-save-result")
    assert b'app_id=Some("files")' not in desktop.log.read_bytes()[log_position:]
    failed_save(desktop, folder, region_size, copied)

    with screenshot_process(desktop) as (start, rows, children), editor(desktop, start=start):
        capture_region(desktop)
        desktop.step("Save As opens Files directly; Escape restores the same capture")
        review = (195, 190, 540, 330)
        selection = desktop.until_frame(lambda _: True).crop(*review)
        prior = set(folder.parent.rglob("*.png"))
        started = time.monotonic_ns()
        rail_click(desktop, 748)
        files_listed(rows, folder, opening=True)
        first_map(desktop, rb'app_id=Some\("files"\)', started)
        assert list(children().values()) == [b"save-here"]
        crop_for_review(desktop, "native-save-here", (0, 0, 1920, 1080))
        desktop.key("Escape")
        desktop.golden(review, selection)
        assert not children()
        crop_for_review(desktop, "native-save-cancelled", (0, 0, 1920, 1080))
        assert set(folder.parent.rglob("*.png")) == prior

        desktop.step("right-click Save, browse to Pictures in Files, and click Save here")
        x, y = rail_point(700, 492)
        menu = (x + 5, y + 5, 96, 25)
        idle = desktop.until_frame(lambda _: True).crop(*menu)
        desktop.pointer(f"move {x} {y}", "button right down", "button right up")
        desktop.region(menu, lambda frame: frame.max_difference(idle) > 24)
        check_save_as_feedback(desktop, x, y, children)
        click(desktop, x + 40, y + 16)
        files_listed(rows, folder, opening=True)
        desktop.key("Alt+Up")
        files_listed(rows, folder.parent)
        picker = children()
        assert list(picker.values()) == [b"save-here"]
        crop_for_review(desktop, "native-save-pictures", (0, 0, 1920, 1080))

        with exported(
            folder.parent, region_size, expected_bytes=copied, review=(desktop, "native")
        ):
            confirm_directory(desktop)

    assert all(not Path(f"/proc/{pid}").exists() for pid in picker)
    screenshot_result(desktop, "native-save-result")

    with (
        screenshot_process(desktop, files=False) as (start, _, children),
        editor(desktop, start=start),
    ):
        capture_region(desktop)
        save_without_files(desktop, folder, region_size, copied, children)

    with config_edit(desktop, allow_cursor_capture), editor(desktop):
        desktop.step("annotate a region, undo, redo, then close with Ctrl+C")
        capture_region(desktop)
        annotations(desktop)
        desktop.key("Ctrl+c")

    annotated = desktop.run("wl-paste", "--type", "image/png")
    assert dimensions(annotated) == region_size
    assert annotated != copied, "Ctrl+C did not replace the clipboard image"

    desktop.step("select a real window and save directly")

    started = time.monotonic_ns()

    with desktop.launch(["files"], rb'app_id=Some\("files"\)'):
        first_map(desktop, rb'app_id=Some\("files"\)', started)

        with editor(desktop):
            rail_click(desktop, 448)
            click(desktop, 930, 390)
            desktop.region((641, 1010, 28, 24), lambda frame: max(frame.data) > 160)

            with exported(folder):
                rail_click(desktop, 700)

    desktop.step("discard an output selection, then save an output with Shift+Print")
    prior = set(folder.parent.rglob("*.png"))

    with editor(desktop):
        rail_click(desktop, 550)
        desktop.key("Escape")

    with exported(folder, (1920, 1080)):
        desktop.key("Shift+Print")

    assert set(folder.parent.rglob("*.png")) == prior

    desktop.step("choose a delay, include the cursor and change the save location")
    modes = (775, 1010, 230, 29)
    idle = desktop.until_frame(lambda _: True).crop(*modes)

    with (
        screenshot_process(desktop, animations=False) as (start, rows, children),
        editor(desktop, start=start),
    ):
        for x in (343, 448, 550):
            check_button_feedback(desktop, rail_point(x, 492), (100, 150))

        check_button_feedback(desktop, rail_point(639, 492), (100, 150))
        settings = (*rail_point(607, 369), 30, 12)
        hidden = desktop.until_frame(lambda _: True).crop(*settings)

        with deadline("the screenshot settings did not open"):
            desktop.until_frame(
                lambda frame: frame.crop(*settings).max_difference(hidden) > 40,
                trigger=lambda: rail_click(desktop, 639),
            )

        check_button_feedback(desktop, rail_point(622, 375), (100, 150))
        delay_menu = (*rail_point(590, 393), 64, 60)
        closed = desktop.until_frame(lambda _: True).crop(*delay_menu)

        with deadline("the screenshot delay choices did not open"):
            desktop.until_frame(
                lambda frame: frame.crop(*delay_menu).max_difference(closed) > 40,
                trigger=lambda: rail_click(desktop, 622, 375),
            )

        for y in (405, 426, 447):
            check_button_feedback(desktop, rail_point(622, y), (100, 150))

        rail_click(desktop, 622, 426)
        desktop.pointer("move 100 150")

        with deadline("the screenshot delay choices did not close"):
            desktop.golden(delay_menu, closed, tolerance=4)

        delay_value = (*rail_point(598, 368), 50, 20)
        desktop.region(delay_value, lambda frame: max(frame.crop(0, 0, 40, 20).data) > 125)
        cursor = (*rail_point(602, 397), 40, 22)
        before = desktop.until_frame(lambda _: True).crop(*cursor)
        check_button_feedback(desktop, rail_point(622, 406), (100, 150))
        rail_click(desktop, 622, 406)
        desktop.region(cursor, lambda frame: frame.max_difference(before) > 40)
        check_button_feedback(desktop, rail_point(622, 437), (100, 150))
        rail_click(desktop, 622, 437)
        files_listed(rows, folder, opening=True)
        assert list(children().values()) == [b"directory"]
        crop_for_review(desktop, "native-select-folder", (0, 0, 1920, 1080))
        desktop.key("Alt+Up")
        files_listed(rows, folder.parent)
        before_confirm = time.monotonic_ns()

        with deadline("Screenshot did not resume after selecting the save location"):
            confirm_directory(desktop)
            first_map(desktop, rb'namespace="screenshot"', before_confirm)
            desktop.region(modes, lambda frame: frame.max_difference(idle) > 24)

        assert not children()
        desktop.step("select the region, check that the overlay hides, then save with cursor")
        drag(desktop, 230, 230, 690, 480)
        desktop.pointer("move 455 400")
        desktop.golden(modes, idle)
        desktop.region((641, 1010, 28, 24), lambda frame: max(frame.data) > 160)

        with exported(folder.parent, region_size, different_from=copied):
            rail_click(desktop, 700)


def failed_save(desktop, folder, size, copied):
    badge = (720, 55, 480, 39)

    with blocked_destination(folder) as original, editor(desktop):
        capture_region(desktop)
        idle = desktop.until_frame(lambda _: True).crop(*badge)
        desktop.step(
            "report a blocked destination and keep the selected screenshot",
            [("action", r"screenshot action failed: .*", "destination occupied by a file")],
        )
        frame = desktop.until_frame(
            lambda frame: frame.crop(*badge).max_difference(idle) > 32,
            trigger=lambda: rail_click(desktop, 700),
        )
        assert frame.pixel(400, 390) == (34, 96, 142)
        assert folder.read_bytes() == original
        folder.unlink()
        desktop.step("save the same image after repairing the destination")

        with exported(folder, size, expected_bytes=copied):
            rail_click(desktop, 700)
