"""Verify Files action feedback through real pointer input and frames."""

import hashlib
import shutil
import subprocess
import time
from functools import wraps
from pathlib import Path

from captures import capture
from files_modal import above, buttons, card_frame, centre, content, modal_card
from frame_settle import settled
from pointer_feedback import allow_cursor_capture, cursor_image, cursor_pixels, cursor_theme
from shell_cases import changed
from visuals import config_edit, deadline


def cursor_capture(case):
    @wraps(case)
    def run(desktop, *args):
        with config_edit(desktop, lambda config: allow_cursor_capture(config, "flow-client")):
            return case(desktop, *args)

    return run


def discard_old_frames(desktop):
    # Keep the latest frame for baselines and bound the private sandbox's frame storage.
    frames = sorted(desktop.frames.glob("*.ppm"))

    for path in frames[:-1]:
        path.unlink(missing_ok=True)


def assert_cursor(desktop, shape):
    directory, nominal = cursor_theme(desktop)
    capture = desktop.home / ".files-cursor"
    binaries = Path(shutil.which("wm-bench", path=desktop.env["PATH"])).parent
    _, (expected_x, expected_y), _ = cursor_image(directory / shape, nominal)

    with deadline(f"capture Files {shape} cursor"):
        process = subprocess.run(
            [binaries / "examples/flow-client", "cursor-session", capture],
            input=f"h {expected_x} {expected_y}\nf\nx\n".encode(),
            stderr=subprocess.PIPE,
            env=desktop.env,
            check=True,
        )

    lines = process.stderr.splitlines()
    _, _, width, height = next(line for line in lines if line.startswith(b"cursor ready ")).split()
    width, height = int(width), int(height)
    assert b"cursor matched" in lines, (shape, lines)
    pixels = capture.read_bytes()
    assert len(pixels) == width * height * 4

    def score(name):
        samples = cursor_pixels(directory / name, nominal)
        matches = 0

        for dx, dy, red, green, blue in samples:
            x, y = dx + expected_x, dy + expected_y

            if 0 <= x < width and 0 <= y < height:
                index = 4 * (y * width + x)
                matches += pixels[index : index + 4] == bytes((blue, green, red, 255))

        return matches / len(samples)

    expected = score(shape)
    other = score("default" if shape == "pointer" else "pointer")
    assert expected > 0.6 and expected > other + 0.1, (shape, lines, expected, other)


def hover_and_cancel(desktop, point, away, bounds=None, *, idle=None, leave=False, press_delta=2):
    x, y = point
    bounds = bounds or (x - 6, y - 6, 12, 12)
    ax, ay = away
    baseline = settled(desktop, bounds) if idle is None else idle.crop(*bounds)
    last = baseline

    def watch(predicate, *commands):
        def matches(frame):
            nonlocal last
            last = frame.crop(*bounds)

            return predicate(last)

        return desktop.until_frame(
            matches,
            trigger=lambda: desktop.pointer(*commands),
        ).crop(*bounds)

    with deadline(f"Files hover at {point}"):
        hover = watch(lambda crop: crop.max_difference(baseline) > 3, f"move {x} {y}")

    assert_cursor(desktop, "pointer")

    with deadline(f"Files press at {point}"):
        watch(lambda crop: crop.max_difference(hover) > press_delta, "button left down")

    try:
        with deadline(f"Files drag-off at {point}"):
            watch(lambda crop: crop.max_difference(baseline) <= 2, f"move {ax} {ay}")
    except AssertionError as error:
        error.add_note(f"Idle {baseline.pixel(0, 0)}, after drag {last.pixel(0, 0)}")
        raise

    with deadline(f"Files hover before canceled release at {point}"):
        watch(lambda crop: crop.max_difference(baseline) > 3, f"move {x} {y}")

    desktop.pointer("button left up")

    if leave:
        with deadline(f"Files idle after canceled release at {point}"):
            watch(lambda crop: crop.max_difference(baseline) <= 2, f"move {ax} {ay}")


def hover_action(desktop, point):
    x, y = point
    bounds = (x - 6, y - 6, 12, 12)
    idle = settled(desktop, bounds)

    with deadline(f"Files hover at {point}"):
        desktop.until_frame(
            lambda frame: frame.crop(*bounds).max_difference(idle) > 3,
            trigger=lambda: desktop.pointer(f"move {x} {y}"),
        )

    assert_cursor(desktop, "pointer")


def capture_sort_menu(desktop, trace):
    desktop.step("see the Grid background actions and all four sort choices")
    x, y = 1200, 620
    desktop.pointer(f"move {x} {y}", "button right down", "button right up")

    with deadline("Grid did not open the empty area menu"):
        line = trace(b"files-menu-ready", b"height=296", b"child=false")

    width = round(int(line.split(b"width=")[1].split()[0]) * 1.15)
    top = y + round((7 * 32 + 16) * 1.15)
    opener = (x + width - 34, top + 28)
    padding = (x + 80, y + 6)

    with deadline("Grid context popup did not render"):
        desktop.until_frame(lambda shot: shot.pixel(opener[0] - 6, opener[1] - 6) == (73, 51, 102))

    for row, sections in ((0, 0), (1, 0), (2, 0), (3, 1), (4, 1), (5, 1), (6, 2)):
        point = (opener[0], y + round((24 + row * 32 + sections * 8) * 1.15))

        if row == 2:
            check_disabled(desktop, point)
        else:
            hover_and_cancel(desktop, point, padding)

    hover_and_cancel(desktop, opener, padding)
    desktop.pointer(f"move {opener[0]} {opener[1]}", "button left down", "button left up")

    with deadline("Sort by did not open its submenu"):
        trace(b"files-menu-ready", b"child=true")

    child_x = x + width
    # The four-row submenu is moved up when it would run past the bottom of the output.
    child_top = min(top, desktop.until_frame(lambda _: True).height - round(152 * 1.15))

    with deadline("Grid sort choices did not render"):
        desktop.until_frame(lambda shot: shot.pixel(child_x + 114, child_top + 22) == (73, 51, 102))

    for row in range(4):
        point = (child_x + 76, child_top + round((24 + row * 32) * 1.15))
        hover_and_cancel(desktop, point, (child_x + 50, child_top + 6))

    desktop.key("Escape", "Escape")


def capture_open_with(desktop, x, y, trace, other):
    desktop.step("see Open With search, default toggle and matching applications")
    field = (x + 25, y + 29)
    desktop.pointer(f"move {other[0]} {other[1]}", "button left down", "button left up")

    with deadline("Open With application search did not appear"):
        line = trace(b"files-menu-ready", b"child=false")
        width = round(int(line.split(b"width=")[1].split()[0]) * 1.15)
        desktop.until_frame(lambda shot: shot.pixel(x + width - 35, y + 11) == (73, 51, 102))

    desktop.pointer(f"move {field[0]} {field[1]}")
    assert_cursor(desktop, "text")
    desktop.pointer("button left down", "button left up")
    desktop.text("Journey")

    for row in (1, 2, 3):
        hover_and_cancel(desktop, (x + 300, y + round((24 + row * 32) * 1.15)), field)

    desktop.key("Escape")


def lower_middle(frame):
    return (frame.width // 4, frame.height // 2, frame.width // 2, frame.height // 2)


def capture_conflict(desktop, trace):
    desktop.step("see the copy conflict decisions and skip the replacement")
    desktop.key("Ctrl+v")
    trace(b"files-op-conflict")
    red = bytes((255, 140, 144))
    idle = desktop.until_frame(lambda shot: red in shot.crop(*lower_middle(shot)).data)
    capture(idle, "dialog-conflict")
    card = modal_card(idle)
    assert card, "Conflict modal is not frosted glass"
    away = above(card)
    points = buttons(card, ["Skip", "Keep both", "Replace"])

    for point in points:
        hover_and_cancel(desktop, point, away, idle=idle, leave=True)

    # File name 24, gap 8, two 28 px rows, gap 8, then the 32 px checkbox row.
    checkbox = centre(content(card, 96, 32))
    hover_and_cancel(desktop, checkbox, away, idle=idle, leave=True, press_delta=1)
    desktop.pointer(f"move {checkbox[0]} {checkbox[1]}", "button left down", "button left up")
    x, y = points[0]
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")

    with deadline("Skip did not resolve both copy conflicts"):
        trace(b"files-op-done kind=copy")


def capture_archive_progress(desktop, frame):
    discard_old_frames(desktop)
    desktop.step("see the archive progress pill and cancel an armed Cancel operation")
    pill = (frame.width // 2, frame.height - 17)
    x, y = pill
    pill_sample = (x - 80, y - 10, 160, 20)
    changed(desktop, pill_sample, frame.crop(*pill_sample))
    idle = desktop.until_frame(lambda _: True)
    hover_and_cancel(desktop, pill, (x, frame.height // 2), idle=idle, leave=True)
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")
    _, card = card_frame(desktop, "Archive progress sheet did not open")
    capture(desktop.until_frame(lambda _: True), "dialog-progress")
    (cancel,) = buttons(card, ["Cancel operation"])
    hover_and_cancel(desktop, cancel, above(card))


def check_operation_error(desktop):
    _, card = card_frame(desktop, "Operation error sheet did not open")
    capture(desktop.until_frame(lambda _: True), "dialog-error")
    away = above(card)
    # A single extract has no remaining items to skip: Cancel, then the primary Retry.
    points = buttons(card, ["Cancel", "Retry"])

    for point in points:
        hover_and_cancel(desktop, point, away, leave=True)

    row = (card[0], points[0][1] - 26, card[2], 52)
    resting = desktop.until_frame(lambda _: True).crop(*row)
    desktop.key("shift+Tab")

    with deadline("Shift+Tab did not draw a focus ring on an answer"):
        ringed = desktop.until_frame(lambda shot: shot.crop(*row).max_difference(resting) > 20)

    ringed = ringed.crop(*row)
    desktop.key("Tab")

    with deadline("Tab did not move the focus ring to the other answer"):
        desktop.until_frame(lambda shot: shot.crop(*row).max_difference(ringed) > 20)

    x, y = points[0]
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")


def check_extract_feedback(desktop, row, trace):
    frame = desktop.until_frame(lambda _: True)
    x, y = row
    menu_x = x + 240

    with deadline("Archive context menu did not render"):
        menu = desktop.until_frame(lambda shot: shot.pixel(menu_x, y + 110) == (73, 51, 102))

    for offset in (110, 151):
        hover_and_cancel(desktop, (menu_x, y + offset), (x + 80, y + 6), idle=menu, leave=True)

    desktop.pointer(f"move {menu_x} {y + 151}", "button left down", "button left up")
    trace(b"files-extract-destination")
    editor, card = card_frame(desktop, "Extract to folder did not open")
    capture(editor, "dialog-extract")
    away = above(card)
    actions = buttons(card, ["Cancel", "Browse", "Extract"])

    for action in actions:
        hover_and_cancel(desktop, action, away, idle=editor, leave=True)

    focus_zone = (actions[0][0] - 60, actions[0][1] - 26, 120, 52)
    resting = desktop.until_frame(lambda _: True).crop(*focus_zone)
    desktop.key("Tab")

    with deadline("Tab did not draw a focus ring on Cancel"):
        desktop.until_frame(lambda shot: shot.crop(*focus_zone).max_difference(resting) > 20)

    desktop.key("shift+Tab")

    with deadline("Shift+Tab did not return focus to the name"):
        desktop.until_frame(lambda shot: shot.crop(*focus_zone).max_difference(resting) < 12)

    browser_controls = (frame.width - 480, 6, 300, 48)
    before = desktop.until_frame(lambda _: True).crop(*browser_controls)
    browse = actions[1]
    desktop.pointer(f"move {browse[0]} {browse[1]}", "button left down", "button left up")
    changed(desktop, browser_controls, before)

    for offset in (396, 284):
        hover_and_cancel(desktop, (frame.width - offset, 32), away)

    desktop.pointer(f"move {frame.width - 284} 32", "button left down", "button left up")
    desktop.pointer(f"move {away[0]} {away[1]}")
    desktop.golden(browser_controls, before, tolerance=3)
    cancel = actions[0]
    desktop.pointer(f"move {cancel[0]} {cancel[1]}", "button left down", "button left up")


def check_disabled(desktop, point, *, idle=None):
    x, y = point
    bounds = (x - 6, y - 6, 12, 12)
    baseline = (idle or desktop.until_frame(lambda _: True)).crop(*bounds)
    desktop.pointer(f"move {x} {y}", "button left down")
    assert_cursor(desktop, "default")
    desktop.pointer("button left up")
    desktop.golden(bounds, baseline, tolerance=2)


INTER_SUBLABEL = "bae81ddc438bccfe00f914a1a2c17d65e2a486481b92538d782f08d42579402f"


def sublabel_matches(frame, origin, background):
    left, top = origin
    area = frame.crop(left + 54, top + 632, 231, 29)
    points = [
        (x, y)
        for y in range(area.height)
        for x in range(area.width)
        if bytes(area.pixel(x, y)) != background
    ]
    assert points, "Permission scope sublabel is missing"
    x, y = zip(*points, strict=True)
    ink = area.crop(min(x), min(y), max(x) - min(x) + 1, max(y) - min(y) + 1)
    assert hashlib.sha256(ink.data).hexdigest() == INTER_SUBLABEL


def action_captions_are_regular(frame, left, top):
    # Count strongly covered pixels inside the two captions at 1.15.
    for label, x, y, width, regular_limit in (
        ("Open", 514, 249, 68, 132),
        ("Change…", 507, 300, 84, 210),
    ):
        crop = frame.crop(left + x, top + y, width, 22)
        solid_ink = sum(red > 170 for red in crop.data[::3])
        assert 60 < solid_ink < regular_limit, f"{label} caption ink: {solid_ink} pixels"


def filtered_account_row(desktop, left, top, name, y, permissions, *, system=False):
    tail = (left + 420, top + round((y + (240 if system else 139)) * 1.15), 90, 8)
    baseline = permissions.crop(*tail)

    with deadline("Permissions account dropdown did not expand"):
        desktop.until_frame(lambda shot: shot.crop(*tail).max_difference(baseline) > 2)

    with deadline(f"Permissions did not filter the list to {name}"):
        frame = desktop.until_frame(
            lambda shot: shot.crop(*tail).max_difference(baseline) <= 2,
            trigger=lambda: desktop.text(name),
        )

    return y + 80 + 30 * system, frame


def dropdown_edges_match(frame, origin):
    left, top = origin

    def edges(y, color):
        row = frame.crop(left + 320, top + y, 300, 1)
        pixels = [x for x in range(row.width) if bytes(row.pixel(x, 0)) == color]

        return min(pixels), max(pixels)

    # An open dropdown tints its field with the hover colour.
    field = edges(265, bytes.fromhex("404246"))
    popup = edges(346, bytes.fromhex("212328"))
    assert all(abs(a - b) <= 1 for a, b in zip(field, popup, strict=True)), (field, popup)


def check_places_feedback(desktop, listed):
    sample = (209, 154, 12, 12)
    idle = desktop.until_frame(lambda _: True).crop(*sample)

    with deadline("Pictures link did not show pointer feedback"):
        desktop.pointer("move 170 160")
        hover = desktop.region(sample, lambda crop: crop.max_difference(idle) > 3)
        assert_cursor(desktop, "pointer")
        desktop.pointer("button left down")
        listed()
        pressed = desktop.region(sample, lambda crop: crop.max_difference(hover) > 3)
        desktop.pointer("button left up")
        desktop.region(sample, lambda crop: crop.max_difference(pressed) > 2)
