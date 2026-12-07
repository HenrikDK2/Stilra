"""Drive the standalone screenshot editor with the private desktop's input."""

import re
import time
from contextlib import ExitStack, closing, contextmanager
from itertools import islice
from pathlib import Path

from frame_pixels import Frame
from pointer_feedback import check_save_as_feedback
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
from visuals import deadline, first_map


def live_chip(rail):
    return bytes((242, 85, 90)) * 4 in rail.data


def drag(desktop, x, y, end_x, end_y):
    desktop.pointer(f"move {x} {y}", "button left down", f"move {end_x} {end_y}", "button left up")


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


def annotations(desktop):
    toolbar = (555, 950, 815, 114)
    rail_click(desktop, 244)
    edge = (699, 270, 7, 170)
    outside = desktop.until_frame(lambda _: True).crop(*edge)
    drag(desktop, 689, 230, 713, 230)
    desktop.region(edge, lambda frame: frame.max_difference(outside) > 24)
    drag(desktop, 713, 230, 690, 230)
    desktop.golden(edge, outside)
    rail_click(desktop, 212)
    tools = (
        ("arrow", 340),
        ("rectangle", 276),
        ("ellipse", 308),
        ("pen", 372),
        ("highlighter", 404),
        ("text", 436),
        ("blur", 468),
        ("pixelate", 500),
    )

    for index, (tool, tool_x) in enumerate(tools):
        desktop.step(f"draw a screenshot {tool}")
        x = 265 + (index % 4) * 100
        y = 266 + (index // 4) * 80

        # Blur and pixelate cross earlier marks on the solid wallpaper.
        if index >= 6:
            x, y = 265 + (index - 6) * 100, 265

        area = (x, y, 65, 40)
        old = desktop.until_frame(lambda _: True).crop(*area)
        rail_click(desktop, tool_x)

        if index == 0:
            desktop.step("use annotation color and width controls")
            swatches = (*rail_point(275, 360), 172, 24)
            desktop.region(swatches, live_chip)

            for swatch in (289, 307, 325, 342, 360, 378, 307):
                rail_click(desktop, swatch, 369)

            rail_click(desktop, 341, 404)
        elif tool in {"blur", "pixelate"}:
            rail_click(desktop, tool_x + 16, 402)

        if tool == "text":
            prompt = (780, 68, 208, 22)
            idle = desktop.until_frame(lambda _: True).crop(*prompt)
            click(desktop, x, y)
            opened = desktop.region(prompt, lambda frame: frame.max_difference(idle) > 24)
            desktop.text("Wrong")
            desktop.key("Shift+Home")
            desktop.text("Note")
            desktop.region(prompt, lambda frame: frame.max_difference(opened) > 24)
            desktop.key("Return")
        else:
            drag(desktop, x, y, x + 72, y + 53)

        annotated = desktop.region(area, lambda frame: frame.max_difference(old) > 16)

    desktop.step("undo and redo the last annotation")
    desktop.pointer("move %d %d" % rail_point(544, 492))
    tip = (*rail_point(509, 440), 80, 40)
    crop_for_review(
        desktop, "editor-tooltip", toolbar, lambda frame: max(frame.crop(*tip).data) > 175
    )
    rail_click(desktop, 544)
    desktop.golden(area, old)
    rail_click(desktop, 576)
    desktop.golden(area, annotated)


def exercise_editor(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    # Fractional-scale projection rounds the two drag edges separately.
    region_size = (460, 251)
    first_drags(desktop, folder, region_size)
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

    with editor(desktop):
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

    with screenshot_process(desktop) as (start, rows, children), editor(desktop, start=start):
        rail_click(desktop, 639)
        options = (*rail_point(581, 357), 83, 110)
        initial = desktop.region(options, lambda frame: max(frame.data) > 140)
        rail_click(desktop, 622, 375)
        desktop.region(options, lambda frame: frame.max_difference(initial) > 40)
        desktop.key("Down", "Return")
        delay_value = (*rail_point(598, 368), 50, 20)
        desktop.region(delay_value, lambda frame: max(frame.crop(0, 0, 40, 20).data) > 125)
        cursor = (*rail_point(602, 397), 40, 22)
        before = desktop.until_frame(lambda _: True).crop(*cursor)
        rail_click(desktop, 622, 406)
        desktop.region(cursor, lambda frame: frame.max_difference(before) > 40)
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
