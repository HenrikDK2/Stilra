"""Verify the Files path bar with pointer input and fractional-scale frames."""

import os
from pathlib import Path

from files_drag_trash import click, open_path
from files_feedback import assert_cursor, hover_and_cancel
from visuals import deadline, field_caret


FIELD_SELECTION = bytes((43, 82, 125))


def check_mouse_history(desktop, folder, branch, trace):
    def expect_listing(path):
        assert b'path="' + os.fsencode(path) + b'"' in trace(b"files-listed ")

    def thumb(code):
        desktop.pointer("move 600 200", f"button {code} down", f"button {code} up")

    desktop.step("navigate folder history with the mouse thumb buttons")
    back, forward = 275, 276  # Linux BTN_SIDE and BTN_EXTRA
    thumb(back)
    open_path(desktop, folder.parent, expect_listing)
    open_path(desktop, folder, expect_listing)
    thumb(back)
    expect_listing(folder.parent)
    thumb(forward)
    expect_listing(folder)
    thumb(forward)
    thumb(back)
    expect_listing(folder.parent)
    thumb(back)
    expect_listing(desktop.home)
    open_path(desktop, branch, expect_listing)
    thumb(forward)
    thumb(back)
    expect_listing(desktop.home)
    thumb(forward)
    expect_listing(branch)

    desktop.key("Ctrl+n")
    expect_listing(branch)
    trace(b"files-ready ")
    desktop.key("Super+Shift+2", "Super+2")
    thumb(278)  # Linux BTN_BACK
    open_path(desktop, folder, expect_listing)
    thumb(278)
    expect_listing(branch)
    thumb(277)  # Linux BTN_FORWARD
    expect_listing(folder)
    desktop.key("Ctrl+w", "Super+1")
    thumb(back)
    expect_listing(desktop.home)


def edit_path(desktop, trace, focus):
    desktop.step("see the Files location caret, focus border and selection")
    bounds = (0, 0, 1450, 78)

    def find_caret(frame):
        return field_caret(frame, focus)

    before = desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) is not None,
        trigger=lambda: desktop.key("Ctrl+l"),
    ).crop(*bounds)
    desktop.pointer("move 420 30")
    assert_cursor(desktop, "text")
    initial = find_caret(before)
    typed = desktop.until_frame(
        lambda frame: (caret := find_caret(frame.crop(*bounds))) is not None and caret > initial,
        trigger=lambda: desktop.text("W"),
    ).crop(*bounds)
    caret = find_caret(typed)
    desktop.region(
        bounds,
        lambda frame: find_caret(frame) is None and focus * 32 in frame.data,
    )
    trace(b"files-caret-idle")
    desktop.region(bounds, lambda frame: find_caret(frame) == caret)
    desktop.until_frame(
        lambda frame: FIELD_SELECTION * 32 in frame.crop(*bounds).data,
        trigger=lambda: desktop.key("Shift+Home"),
    )

    def cut():
        desktop.key("Ctrl+x")
        trace(b"files-clipboard set")

    desktop.until_frame(
        lambda frame: (
            focus * 32 in (pixels := frame.crop(*bounds).data)
            and FIELD_SELECTION * 32 not in pixels
        ),
        trigger=cut,
    )
    desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) == caret,
        trigger=lambda: desktop.key("Ctrl+v"),
    )
    desktop.key("Escape")


def seed_path_expansion(home, config):
    root = home / ".Journey Path"
    child = root / "Library Corner"
    child.mkdir(parents=True)
    (child / "welcome.txt").write_text("Path expansion fixture")
    (Path(config) / "user-dirs.dirs").write_text('XDG_DOWNLOAD_DIR="$HOME"\n')

    return root, child


def expand_path_field(desktop, fixture, listed, trace):
    root, child = fixture
    desktop.step("navigate with HOME and complete a configured XDG directory alias")

    with deadline("Files did not open the expanded HOME path"):
        desktop.key("Ctrl+l", "Ctrl+a")
        desktop.text(f"$HOME/{root.name}")
        desktop.key("Return")
        trace(b"files-listed n=1 ", b'path="' + os.fsencode(root) + b'"')

    with deadline("Files did not complete the expanded XDG path"):
        desktop.key("Ctrl+l", "Ctrl+a")
        desktop.text(f"${{XDG_DOWNLOAD_DIR}}/{root.name}/Lib")
        desktop.key("Tab")
        trace(b"files-path-completed ", b'path="' + os.fsencode(child) + b'"')
        desktop.key("Return")
        trace(b"files-listed n=1 ", b'path="' + os.fsencode(child) + b'/"')

    open_path(desktop, desktop.home, listed)


def inspect_breadcrumb(desktop, listed):
    desktop.step("see plain current crumb and balanced hover on its parent at 1.15")
    parent = desktop.home / ".MMMMMMMM"
    current = parent / "YYYYYY"
    current.mkdir(parents=True)
    desktop.pointer("move 120 380")
    open_path(desktop, current, listed)

    def ink_runs(frame):
        strip = frame.crop(225, 19, 650, 25)
        occupied = [
            x + 225
            for x in range(strip.width)
            if any(strip.pixel(x, y)[0] > 65 for y in range(strip.height))
        ]
        runs = []

        for x in occupied:
            if runs and x - runs[-1][1] <= 5:
                runs[-1] = (runs[-1][0], x)
            else:
                runs.append((x, x))

        return runs

    def parent_run(frame):
        runs = ink_runs(frame)
        return next(
            (
                (left, right, current_left, current_right)
                for (left, right), (arrow_left, arrow_right), (current_left, current_right) in zip(
                    runs, runs[1:], runs[2:]
                )
                if right - left > 85
                and arrow_right - arrow_left <= 8
                and 50 < current_right - current_left < 80
            ),
            None,
        )

    with deadline("Files path did not show the parent and current labels"):
        idle = desktop.until_frame(lambda frame: parent_run(frame) is not None)

    left, right, current_left, current_right = parent_run(idle)
    root_left, root_right = ink_runs(idle)[0]
    x = (left + right) // 2
    current_x = (current_left + current_right) // 2
    ink_y = [
        y
        for y in range(6, 49)
        if any(idle.pixel(column, y)[0] > 110 for column in range(left, right + 1))
    ]
    y = (min(ink_y) + max(ink_y)) // 2
    sample_y = min(ink_y) - 4
    assert idle.pixel(current_x, sample_y) == idle.pixel(left - 13, sample_y)

    with deadline("Hover did not paint a neutral breadcrumb pill"):
        hovered = desktop.until_frame(
            lambda frame: 5 <= frame.pixel(x, sample_y)[0] - idle.pixel(x, sample_y)[0] <= 22,
            trigger=lambda: desktop.pointer(f"move {x} {y}"),
        )

    changed_x = [
        column
        for column in range(left - 12, right + 13)
        if hovered.pixel(column, sample_y) != idle.pixel(column, sample_y)
    ]
    assert abs((left - changed_x[0]) - (changed_x[-1] - right)) <= 1, changed_x
    assert hovered.pixel(current_x, sample_y) == idle.pixel(current_x, sample_y)
    bounds = (x - 5, sample_y, 10, 4)
    desktop.until_frame(
        lambda frame: frame.crop(*bounds).max_difference(idle.crop(*bounds)) <= 2,
        trigger=lambda: desktop.pointer("move 120 380"),
    )
    hover_and_cancel(desktop, (x, y), (120, 380), bounds, idle=idle)

    with deadline("Files crumbs did not open their folders"):
        click(desktop, current_x, y)
        listed(current)
        click(desktop, x, y)
        listed(parent)
        click(desktop, (root_left + root_right) // 2, y)
        listed(Path("/"))

    desktop.pointer("move 120 380")
    desktop.key("Alt+Home")
    listed(desktop.home)
