"""Verify Files launches scripts, AppImages and a terminal."""

import os
import subprocess
from collections import deque
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents
from launch_survival import launched_foot
from files_custom import verify_custom_menu
from files_drag_trash import click, open_path
from files_fixture import fixture_png, save_preview
from files_viewer_motion import verify_slide
from files_views import ACCENT, CARD
from visuals import deadline


@contextmanager
def file_window(desktop, folder, env, config=None, *, ready=()):
    desktop.step("launch Files")
    argv = ["files", "--config", str(config), str(folder)] if config else ["files", str(folder)]

    with subprocess.Popen(argv, env=env, stderr=subprocess.PIPE) as process:
        recent = deque(maxlen=8)
        pending = set(ready)

        def trace(*parts):
            try:
                for line in process.stderr:
                    pending.discard(line.rstrip())

                    if not line.startswith((b"files-frame ", b"files-presented", b"files-idle ")):
                        recent.append(line.rstrip())

                    if (parts and all(part in line for part in parts)) or (
                        not parts and not pending
                    ):
                        return line
            except TimeoutError as error:
                error.add_note(
                    f"Expected Files trace {parts or pending!r}, recent events {list(recent)!r}"
                )
                raise

            raise AssertionError(f"Files exited before tracing {parts!r}")

        def listed(path):
            trace(b"files-listed ", b'path="' + os.fsencode(path) + b'"')

        try:
            desktop.mapped(rb'app_id=Some\("files"\)')
            listed(folder)

            if pending:
                trace()

            yield process, trace, listed
        finally:
            process.terminate()
            process.wait(timeout=10)


def install_mime_apps(desktop):
    apps = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    config = Path(desktop.env["XDG_CONFIG_HOME"])
    config.mkdir(exist_ok=True)

    for app in ("open", "alternate"):
        command = desktop.home / f".{app}-command"
        command.write_text(f'echo "$1" > "{desktop.home}/.{app}"\nexec /bin/sh\n')
        (apps / f"journey-{app}.desktop").write_text(
            "[Desktop Entry]\nType=Application\n"
            f"Name=Journey {app.title()}\n"
            f"Exec=foot -a journey-{app} -- /bin/sh {command} %f\n"
            "MimeType=image/png;\n"
        )

    (config / "mimeapps.list").write_text(
        "[Default Applications]\nimage/png=journey-open.desktop;\n"
        "[Added Associations]\nimage/png=journey-open.desktop;journey-alternate.desktop;\n"
        "[Removed Associations]\nimage/png=journey-properties.desktop;\n"
    )


def cross_device_move(desktop, folder, listed, trace):
    desktop.step("cut a read-only tree across filesystems and undo the move")

    with TemporaryDirectory(dir="/dev/shm") as scratch:
        root = Path(scratch)
        assert root.stat().st_dev != folder.stat().st_dev
        tree = root / "notes"
        nested = tree / "reports"
        nested.mkdir(parents=True)
        (nested / "report").write_bytes(b"fixture")
        nested.chmod(0o555)
        open_path(desktop, root, listed)
        desktop.key("Home", "Ctrl+x")
        trace(b"files-clipboard set")
        open_path(desktop, folder, listed)
        desktop.key("Ctrl+v")
        trace(b"files-op-done kind=move status=ok")
        assert not list(root.iterdir())
        assert (folder / "notes/reports/report").read_bytes() == b"fixture"
        desktop.key("Ctrl+z")
        trace(b"files-op-done kind=undo status=ok")
        assert not (folder / "notes").exists()
        assert (nested / "report").read_bytes() == b"fixture"
        assert nested.stat().st_mode & 0o777 == 0o555
        nested.chmod(0o700)


def double_click(desktop):
    desktop.pointer(
        "move 600 113",
        "button left down",
        "button left up",
        "button left down",
        "button left up",
    )


def verify_image_viewer(desktop, listed, trace):
    assert not (Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list").exists()
    trace(b"files-presented")

    def center(frame):
        return frame.pixel(frame.width // 2, frame.height // 2)

    color = (235, 21, 161)
    start = center(desktop.until_frame(lambda frame: center(frame) != color))

    for action, trigger in (
        ("Double-click", lambda: double_click(desktop)),
        ("Enter", lambda: desktop.key("Home", "Return")),
    ):
        desktop.step(f"open an image with {action} and dismiss the embedded viewer")

        with deadline("Files did not show the image in the viewer"):
            trigger()
            trace(b"files-viewer-image-ready")

            desktop.until_frame(lambda frame: center(frame) == color)

        with deadline("Files did not return to the listing"):
            desktop.until_frame(
                lambda frame: center(frame) == start,
                trigger=lambda: desktop.key("Escape"),
            )
            trace(b"files-viewer-closed")

    verify_image_viewer_wrap(desktop, listed, trace)


def verify_image_viewer_wrap(desktop, listed, trace):
    folder = desktop.home / ".viewer-navigation"
    folder.mkdir()
    colors = [(235, 21, 161), (17, 211, 87), (231, 103, 27), (86, 116, 138)]

    for index, color in enumerate(colors, start=1):
        (folder / f"{index}.png").write_bytes(fixture_png(color))

    def show(color, trigger, counter=None):
        with deadline(f"Files viewer did not show {color} with the expected counter"):
            return desktop.until_frame(
                lambda frame: (
                    frame.pixel(frame.width // 2, frame.height // 2) == color
                    and (counter is None or frame.crop(*count_area) == counter)
                ),
                trigger=trigger,
            )

    desktop.step("open the first of four images in Files")
    open_path(desktop, folder, listed)

    def centered(frame):
        # The opening image slides in; measure the stage once it has settled.
        row = frame.row(frame.height // 2)
        image = bytes(colors[0])
        stage = bytes((24, 24, 24))
        edges = (
            row.find(stage),
            row.find(image),
            row.rfind(image) + 3,
            row.rfind(stage) + 3,
        )

        return min(edges) >= 0 and abs((edges[1] - edges[0]) - (edges[3] - edges[2])) <= 9

    with deadline("Files viewer did not settle the opening image"):
        first = desktop.until_frame(centered, trigger=lambda: desktop.key("Home", "Return"))

    trace(b"files-viewer-image-ready")
    stage_color = (24, 24, 24)
    band = bytes(stage_color) * 60
    row = first.row(first.height // 2)
    left = row.find(band) // 3
    right = row.rfind(band) // 3 + 60
    assert 0 <= left < first.width // 2 < right, "Files viewer stage was not visible"
    center = (left + right) // 2
    # The journey's wide Files window uses the 920 px card with 48 px stage insets.
    scale = (right - left) / (920 - 2 * 48)
    footer = next(
        y
        for y in range(first.height // 2, first.height)
        if first.pixel(left + 12, y) != stage_color
    )
    count_area = (
        center - round(28 * scale),
        footer + round(6 * scale),
        round(56 * scale),
        round(36 * scale),
    )
    first_count = first.crop(*count_area)

    def next_image():
        click(desktop, center + round(46 * scale), footer + round(24 * scale))

    for color in colors[1:]:
        desktop.step("click the viewer's right arrow to show the next image")
        last = show(color, next_image)
        trace(b"files-viewer-image-ready")

    assert last.crop(*count_area) != first_count, "Files viewer counter did not advance"

    desktop.step("click the viewer's right arrow at 4 / 4 to return to 1 / 4")
    show(colors[0], next_image, first_count)
    trace(b"files-viewer-image-ready")

    def previous_image():
        click(desktop, center - round(46 * scale), footer + round(24 * scale))

    verify_slide(desktop, colors, (left, right), (next_image, previous_image), show)
    desktop.key("Escape")
    trace(b"files-viewer-closed")


def verify_default(desktop, image, trace, config, listed):

    def present_popup(trigger, sample, label, *, preview=None):
        # Configure can arrive before the popup commits a buffer and accepts pointer input.
        with deadline(f"Files {label} did not appear"):
            frame = desktop.until_frame(lambda frame: frame.pixel(*sample) == CARD, trigger=trigger)

        if preview is not None:
            save_preview(desktop, frame, "open-with", preview)

        return trace(b"files-menu-ready", b"child=false")

    def open_menu():
        return present_popup(lambda: click(desktop, 600, 113, "right"), (622, 168), "context menu")

    def first_row():
        open_menu()
        click(desktop, 644, 142)

    marker = desktop.home / ".open"

    for action, trigger in (
        ("double-click the file", lambda: double_click(desktop)),
        ("press Enter on the file", lambda: desktop.key("Home", "Return")),
        ("click Open in the context menu", first_row),
    ):
        desktop.step(f"{action} to launch the default app")

        with DirectoryEvents(desktop.home, CREATE) as events:
            with launched_foot(desktop, "journey-open", trigger):
                assert os.fsencode(marker.name) in events.names(timeout=5)
                assert marker.read_text().strip() == str(image)

        marker.unlink()

    def open_submenu():
        before = desktop.until_frame(lambda _: True)
        root = open_menu()
        click(desktop, 680, 173)
        child = trace(b"files-menu-ready", b"child=true")
        width = round(int(root.split(b"width=")[1].split()[0]) * 1.15)
        height = round(int(child.split(b"height=")[1].split()[0]) * 1.15)
        region = (620 + width, 165, 55, 55)
        desktop.region(region, lambda area: area.max_difference(before.crop(*region)) > 30)

        return width, height

    desktop.step("click another application in the adjacent menu")
    width, height = open_submenu()

    alternate = desktop.home / ".alternate"

    with DirectoryEvents(desktop.home, CREATE) as events:
        with launched_foot(desktop, "journey-alternate", lambda: click(desktop, 630 + width, 180)):
            assert os.fsencode(alternate.name) in events.names(timeout=5)
            assert alternate.read_text().strip() == str(image)

    desktop.step("choose Other application, search and click Set as default")
    width, height = open_submenu()
    # Sample inside the wider panel, below its shadow and above the search field.
    present_popup(
        lambda: click(desktop, 630 + width, 151 + height - 23),
        (940, 124),
        "application chooser",
        preview=(595, 105, 400, 400),
    )
    click(desktop, 675, 139)
    desktop.text("journey alternate")
    click(desktop, 635, 177)
    desktop.step("hover the matching app row in the context-style chooser")
    sample = (950, 219)

    with deadline("The filtered application row did not settle"):
        desktop.until_frame(lambda frame: frame.pixel(*sample) == CARD)

    with deadline("Application chooser row did not highlight"):
        hovered = desktop.until_frame(
            lambda frame: frame.pixel(*sample) not in (CARD, ACCENT),
            trigger=lambda: desktop.pointer("move 691 219"),
        )

    assert hovered.pixel(612, 219) == CARD
    mimeapps = Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list"

    with DirectoryEvents(mimeapps.parent, MODIFY | MOVED_TO) as events:
        with launched_foot(desktop, "journey-alternate", lambda: click(desktop, 691, 219)):
            assert os.fsencode(mimeapps.name) in events.names(timeout=5)
            assert "image/png=journey-alternate.desktop;" in mimeapps.read_text()

    verify_custom_menu(desktop, config, image.parent, listed, trace)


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
            "move 600 167",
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
    cross_device_move(desktop, folder, listed, trace)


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
