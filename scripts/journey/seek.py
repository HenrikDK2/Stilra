"""Use Seek's real keyboard, pointer, application, document and clipboard paths."""

import os
import shutil
import time
from contextlib import ExitStack
from pathlib import Path

from directory_events import MOVED_TO, DirectoryEvents
from frame_pixels import rgb_png
from visuals import BLUE, config_edit, deadline, first_map, wm_event

SEEK = rb'namespace="stilra-seek"'
SCALE = 1.15


def top_inset(frame, scale=SCALE):
    """Logical top of the query field: a quarter of the output, kept fully on screen."""
    height = round(frame.height / scale)
    return max(0, min(round(height * 0.25), height - 272 - 16))


def position(frame, x, y, scale=SCALE):
    width = min(560, round(frame.width / scale) - 32)
    return (
        round(frame.width / 2 + (x - width / 2) * scale),
        round((top_inset(frame, scale) + y) * scale),
    )


def pixel(frame, x, y):
    return frame.pixel(*position(frame, x, y))


def answer_visible(frame, blank, width=560, scale=SCALE):
    x, y = position(frame, width - 210, 14, scale)
    area = (x, y, round(165 * scale), round(38 * scale))

    return frame.crop(*area).max_difference(blank.crop(*area)) > 48


def open_seek(desktop, key="Alt+space"):
    started = time.monotonic_ns()
    desktop.key(key)
    first_map(desktop, SEEK, started)


def launch_image_viewer(desktop):
    desktop.step("find Image Viewer in Seek and open an image in its standalone window")
    pictures = desktop.home / "Pictures"
    pictures.mkdir(exist_ok=True)
    sample = pictures / "ZZ Viewer journey.png"
    color = (207, 32, 215)
    png(sample, 24, (color,), 24)

    def center_is(frame, rgb):
        return frame.pixel(frame.width // 2, frame.height // 2) == rgb

    try:
        with deadline("Image Viewer did not launch through Seek and the Files picker"):
            open_seek(desktop)
            desktop.text("Image Viewer")
            desktop.until_frame(mark)
            started = time.monotonic_ns()
            desktop.key("Return")
            first_map(desktop, rb'app_id=Some\("files"\)', started)
            desktop.key("End", "Return")
            first_map(desktop, rb'app_id=Some\("image-viewer"\)', started)
            desktop.until_frame(lambda frame: center_is(frame, color))

            started = time.monotonic_ns()
            desktop.key("Ctrl+o")
            first_map(desktop, rb'app_id=Some\("files"\)', started)
            desktop.key("Escape")
            wm_event(desktop, rb'exe="[^"]*/files" msg=client disconnected', started)
            desktop.until_frame(lambda frame: center_is(frame, color))

            started = time.monotonic_ns()
            desktop.key("Escape")
            wm_event(desktop, rb'exe="[^"]*/image-viewer" msg=client disconnected', started)

        desktop.step("open a path in standalone Image Viewer with Files absent from PATH")
        viewer = shutil.which("image-viewer", path=desktop.env["PATH"])
        assert viewer is not None
        single = (36, 201, 188)
        png(sample, 24, (single,), 24)

        with deadline("Standalone Image Viewer did not open the path"):
            started = time.monotonic_ns()

            with desktop.launch(
                ["env", "PATH=/nonexistent", viewer, sample], rb'app_id=Some\("image-viewer"\)'
            ):
                first_map(desktop, rb'app_id=Some\("image-viewer"\)', started)
                desktop.until_frame(lambda frame: center_is(frame, single))
    finally:
        sample.unlink()


def mark(frame, row=0):
    r, _, b = pixel(frame, 20, 98 + 54 * row)
    return r > 145 and r > b + 50


def fixture(root, name, body):
    path = root / name
    path.write_text(body)

    return path


def png(path, width, colors, height):
    scan = b"".join(bytes(color) * (width // len(colors)) for color in colors)
    path.write_bytes(rgb_png(width, height, [scan] * height))


def event_value(path, events):
    next(name for name in events.names() if name == os.fsencode(path.name))
    return path.read_text()


def launch_paths(desktop, shade, red, blue, photo, opened):
    desktop.step("correct a typo and show the desktop entry's absolute icon")
    open_seek(desktop)
    desktop.text("friefox")
    desktop.until_frame(lambda frame: mark(frame) and pixel(frame, 38, 98) == shade)
    started = time.monotonic_ns()
    desktop.key("Return")
    first_map(desktop, rb'app_id=Some\("seek-journey-app"\)', started)
    desktop.key("Alt+F4")

    desktop.step("paint the original image with its aspect ratio and use its default app")
    open_seek(desktop)
    desktop.text("quasar photo.png")

    def artwork(frame):
        return (
            mark(frame)
            and pixel(frame, 28, 98) == red
            and pixel(frame, 47, 98) == blue
            and pixel(frame, 28, 86) != red
            and pixel(frame, 47, 110) != blue
        )

    frame = desktop.until_frame(artwork)
    x, y = position(frame, 460, 98)
    before_hover = pixel(frame, 450, 98)
    desktop.pointer(f"move {x} {y}")
    desktop.until_frame(lambda frame: pixel(frame, 450, 98) != before_hover)
    desktop.pointer("button left down")

    with DirectoryEvents(opened.parent, MOVED_TO) as events:
        started = time.monotonic_ns()
        desktop.pointer("button left up")
        first_map(desktop, rb'app_id=Some\("seek-journey-image"\)', started)
        assert event_value(opened, events) == str(photo)

    desktop.key("Alt+F4")


def clipboard_and_focus(desktop, app, root):
    desktop.step("calculate, copy by pointer and keyboard, then rapidly dismiss to the terminal")
    copied = root / "copied"
    focus = root / "focus"
    monitor = fixture(
        root,
        "clipboard",
        'value=$(cat)\ncase "$value" in 120|81) '
        'printf "%s" "$value" > "$1.tmp"; mv "$1.tmp" "$1";; esac\n',
    )
    terminal = fixture(
        root,
        "terminal",
        'read -r value; printf "%s" "$value" > "$1.tmp"; mv "$1.tmp" "$1"; read -r value\n',
    )
    started = time.monotonic_ns()

    with app(desktop, ["foot", "-a", "seek-journey-focus", "sh", terminal, focus]):
        first_map(desktop, rb'app_id=Some\("seek-journey-focus"\)', started)

        with app(desktop, ["wl-paste", "--watch", "sh", monitor, copied]):
            open_seek(desktop)
            settled = desktop.until_frame(lambda _: True)
            desktop.text("12*(7+3)")
            frame = desktop.until_frame(lambda frame: answer_visible(frame, settled))

            with DirectoryEvents(root, MOVED_TO) as events:
                x, y = position(frame, 498, 35)
                desktop.pointer(f"move {x} {y}", "button left down", "button left up")
                assert event_value(copied, events) == "120"

            open_seek(desktop)
            blank = desktop.until_frame(lambda _: True)
            desktop.text("8*8")
            frame = desktop.until_frame(lambda frame: answer_visible(frame, blank))
            right, y = position(frame, 225, 35)
            left, _ = position(frame, 58, 35)
            desktop.pointer(
                f"move {right} {y}", "button left down", f"move {left} {y}", "button left up"
            )

            with DirectoryEvents(root, MOVED_TO) as events:
                desktop.key("9", "Shift+8", "9", "Return")
                assert event_value(copied, events) == "81"

        baseline = desktop.until_frame(lambda _: True)
        open_seek(desktop)
        desktop.text("quasar photo")
        frame = desktop.until_frame(mark)
        x, y = position(frame, 460, 98)
        desktop.pointer(f"move {x} {y}", "scroll down 8")
        desktop.until_frame(lambda frame: not mark(frame))
        desktop.pointer("scroll up 8")
        desktop.until_frame(mark)
        desktop.key("Down")
        desktop.until_frame(lambda frame: mark(frame, 1) and not mark(frame))
        desktop.key("Up")
        desktop.until_frame(mark)
        desktop.key("Escape")
        area = (*position(baseline, 280, 24), 16, 16)
        desktop.golden(area, baseline.crop(*area), tolerance=2)
        open_seek(desktop)
        desktop.key("f", "Down", "Up", "Escape")
        desktop.golden(area, baseline.crop(*area), tolerance=2)

        with DirectoryEvents(root, MOVED_TO) as events:
            desktop.key("x", "Return")
            assert event_value(focus, events) == "x"


def placement(desktop, key="Super+space", scale=SCALE):
    with deadline("Seek did not open a quarter down the output and dismiss"):
        before = desktop.until_frame(
            lambda frame: (
                frame.pixel(frame.width // 2, position(frame, 0, 38, scale)[1]) == BLUE
                and (frame.width >= 600 or frame.pixel(4, position(frame, 0, 38, scale)[1]) == BLUE)
            )
        )
        width = min(560, round(before.width / scale) - 32)
        area = (*position(before, width // 2 + 20, 24, scale), 16, 16)
        expected = before.crop(*area)
        opened = desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(expected) > 24,
            trigger=lambda: open_seek(desktop, key),
        )
        left, top = position(opened, 0, 0, scale)
        right, _ = position(opened, width, 0, scale)

        if opened.height / scale >= 384:  # tall enough that the quarter is not clamped
            assert abs(top - opened.height / 4) <= 2, (top, opened.height)

        for x in (left - 15, right + 11):
            margin = (x, top + 32, 4, 8)
            difference = opened.crop(*margin).max_difference(before.crop(*margin))
            assert difference <= 8, (margin, difference)

        assert opened.pixel(opened.width // 2, top - 8) == BLUE
        assert opened.pixel(opened.width // 2, top + 3) != BLUE
        assert opened.pixel(left + 8, top + 36) != BLUE
        assert opened.pixel(right - 8, top + 36) != BLUE
        desktop.text("8*8")
        desktop.until_frame(lambda frame: answer_visible(frame, opened, width, scale))
        desktop.key("Escape")
        desktop.golden(area, expected, tolerance=2)
        return before, area


def placement_at_native_scales(desktop):
    for scale in (1, 2):
        desktop.step(f"open Seek a quarter down the output at {scale}×")

        with config_edit(desktop, lambda text: text.replace("scale = 1.15", f"scale = {scale}")):
            placement(desktop, scale=scale)

    desktop.step("keep the Seek field a quarter down when the output scale changes while open")

    with deadline("Seek did not follow the output scale change"):
        open_seek(desktop, "Super+space")

        with config_edit(desktop, lambda text: text.replace("scale = 1.15", "scale = 2")):

            def moved(frame):
                _, top = position(frame, 0, 0, 2)
                middle = frame.width // 2

                # Only the 2x field spans 500 px right of center, so earlier frames never match.
                return (
                    frame.pixel(middle, top - 8) == BLUE
                    and frame.pixel(middle, top + 3) != BLUE
                    and frame.pixel(middle + 500, top + 36) != BLUE
                )

            desktop.until_frame(moved)
            desktop.key("Escape")


def journey(desktop, app):
    from seek_folders import open_folders

    desktop.step("open Seek with the default Super+Space shortcut")
    before, area = placement(desktop)
    placement_at_native_scales(desktop)

    desktop.step("open Seek from a legacy generated Look setting")
    header = "# Generated defaults. Edit freely. Delete a line to keep the built-in default.\n"
    legacy = "# Launcher shortcut command (program and optional arguments).\nlauncher = lookapp\n"

    with config_edit(desktop, lambda config: header + legacy + config):
        with deadline("Legacy generated launcher did not open Seek"):
            open_seek(desktop, "Super+space")
            desktop.key("Escape")
            desktop.golden(area, before.crop(*area), tolerance=2)

    desktop.step("configure a custom Alt+Space binding")
    data = Path(desktop.env["XDG_DATA_HOME"])
    mime = data / "mime"
    mime.mkdir(exist_ok=True)
    fixture(mime, "globs2", "50:image/png:*.png\n")
    entries = data / "applications"
    associations = Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list"
    path = desktop.home / "Seek images"
    path.mkdir()
    photo = path / "Quasar photo.png"
    icon = path / "App mark.png"
    opened = path / "opened"
    shade, red, blue = (243, 29, 217), (242, 25, 30), (19, 76, 240)
    png(photo, 32, (red, blue), 12)
    png(icon, 16, (shade,), 16)
    fixture(path, "Quasar photo notes.txt", "Second result for keyboard navigation.\n")
    fixture(path, "Quasar photo index.txt", "A file for wheel scrolling.\n")
    fixture(path, "Quasar photo draft.txt", "A file for wheel scrolling.\n")
    handler = fixture(
        path, "viewer", 'printf "%s" "$1" > "$2.tmp"; mv "$2.tmp" "$2"; read -r line\n'
    )
    editor = fixture(
        entries,
        "000-seek-journey-app.desktop",
        "[Desktop Entry]\nType=Application\nName=Firefox\n"
        f"Exec=foot -a seek-journey-app\nIcon={icon}\n",
    )
    viewer = fixture(
        entries,
        "seek-journey-image.desktop",
        "[Desktop Entry]\nType=Application\nName=Seek Journey Viewer\nNoDisplay=true\n"
        f'Exec=foot -a seek-journey-image sh "{handler}" %f "{opened}"\nMimeType=image/png;\n',
    )

    before = associations.read_bytes() if associations.exists() else None
    associations.write_text("[Default Applications]\nimage/png=seek-journey-image.desktop;\n")

    with ExitStack() as stack:
        stack.callback(editor.unlink)
        stack.callback(viewer.unlink)

        if before is None:
            stack.callback(associations.unlink)
        else:
            stack.callback(associations.write_bytes, before)

        extra_binding = "\nkeybinds {\n Alt+Space = launcher\n}\n"
        stack.enter_context(config_edit(desktop, lambda config: config + extra_binding))

        image_entry = viewer.read_text()
        image_associations = associations.read_text()
        open_folders(desktop, path, handler, opened, viewer, associations)
        viewer.write_text(image_entry)
        associations.write_text(image_associations)

        with deadline("Seek did not finish its journey", seconds=12):
            launch_image_viewer(desktop)
            launch_paths(desktop, shade, red, blue, photo, opened)
            clipboard_and_focus(desktop, app, path)
