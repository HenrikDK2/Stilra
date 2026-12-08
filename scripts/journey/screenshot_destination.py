"""Use Files as the screenshot destination chooser in the real desktop journey."""

import os
import shutil
import struct
import subprocess
from contextlib import ExitStack, contextmanager
from pathlib import Path

from directory_events import MOVED_TO, DirectoryEvents
from session_io import log_lines
from visuals import config_edit, deadline


@contextmanager
def screenshot_process(desktop, *, files=True, animations=True):
    # Time scale 8 runs the chosen 3 s capture delay in 375 ms.
    env = desktop.env | {"WM_FILES_TRACE": "1", "WM_TEST_TIME_SCALE": "8"}
    env["WM_TEST_ANIMATIONS"] = "on" if animations else "off"
    binary = shutil.which("screenshot", path=env["PATH"])
    assert binary is not None

    if not files:
        empty_path = desktop.home / "standalone-bin"
        empty_path.mkdir(exist_ok=True)
        env["PATH"] = str(empty_path)

    direct = "\napp screenshot {\n share-direct = allow\n}\napp grim {\n share-direct = allow\n}\n"

    with ExitStack() as stack:
        stack.enter_context(config_edit(desktop, lambda config: config + direct))
        trace = desktop.home / "screenshot-picker.trace"
        stream = stack.enter_context(trace.open("wb"))
        rows = log_lines(trace, stack)
        process = None

        def start():
            nonlocal process
            process = subprocess.Popen([binary], env=env, stderr=stream)

        try:
            yield start, rows, lambda: files_children(process.pid)
        except Exception as error:
            error.add_note(trace.read_text(errors="replace")[-3000:])
            raise
        finally:
            if process is not None:
                if process.poll() is None:
                    process.terminate()

                process.wait(timeout=10)


def files_children(pid):
    children = {}

    for task in Path(f"/proc/{pid}/task").glob("*/children"):
        for child in task.read_text().split():
            command = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
            assert Path(os.fsdecode(command[0])).name == "files", command
            assert command[1] == b"--picker-v1", command
            children[int(child)] = command[2]

    return children


def files_listed(rows, folder, *, opening=False):
    ready = not opening
    listed = False
    presented = False
    path = b'path="' + os.fsencode(folder) + b'"'

    with deadline(f"Files did not open {folder}"):
        for row in rows:
            if row.startswith(b"files-ready "):
                ready = True
            elif row.startswith(b"files-listed ") and path in row:
                listed = True
            elif row.startswith(b"files-presented"):
                presented = listed

            if ready and presented:
                return


def confirm_directory(desktop):
    frame = desktop.until_frame(lambda _: True)
    desktop.pointer(
        f"move {frame.width - 50} {frame.height - 30}",
        "button left down",
        "button left up",
    )


def crop_for_review(desktop, name, rect, predicate=None):
    destination = desktop.env.get("WM_PROFILE")

    if destination or predicate:
        frame = desktop.until_frame(predicate or (lambda _: True))

    if destination:
        crop = frame.crop(*rect)
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        path = Path(destination) / f"screenshot-{renderer}-{name}.ppm"
        path.write_bytes(f"P6\n{crop.width} {crop.height}\n255\n".encode() + crop.data)


def screenshot_result(desktop, name):
    if desktop.env.get("WM_PROFILE"):
        crop_for_review(
            desktop,
            name,
            (0, 0, 1920, 1080),
            lambda frame: frame.pixel(1000, 680) == (34, 96, 142),
        )


def dimensions(png):
    assert png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"

    return struct.unpack_from(">II", png, 16)


@contextmanager
def blocked_destination(folder):
    folder.rmdir()
    occupied = b"Destination occupied by an existing file"
    folder.write_bytes(occupied)

    try:
        yield occupied
    finally:
        if folder.is_file():
            folder.unlink()


@contextmanager
def exported(folder, expected=None, *, expected_bytes=None, different_from=None, review=None):
    folder.mkdir(parents=True, exist_ok=True)

    with (
        deadline(f"Screenshot did not export to {folder}"),
        DirectoryEvents(folder, MOVED_TO) as events,
    ):
        yield
        path = folder / os.fsdecode(next(name for name in events.names() if name.endswith(b".png")))

    png = path.read_bytes()
    size = dimensions(png)
    assert expected is None or size == expected, size
    assert expected_bytes is None or png == expected_bytes, "clipboard PNG differs from saved PNG"
    assert different_from is None or png != different_from, "cursor missing from fresh screenshot"
    assert path.stat().st_mode & 0o777 == 0o600

    if review is not None:
        desktop, name = review

        if destination := desktop.env.get("WM_PROFILE"):
            renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
            (Path(destination) / f"screenshot-{renderer}-{name}.png").write_bytes(png)

    path.unlink()


def rail_point(x, y):
    """Project the 960 × 540 reference rail onto the journey's 1.15× output."""
    return round(960 + (x - 480) * 1.15), round(1080 + (y - 540) * 1.15)


def rail_click(desktop, x, y=492):
    click(desktop, *rail_point(x, y))


def click(desktop, x, y):
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")


def assert_save_as_state(desktop, *, enabled):
    x, y = rail_point(748, 492)
    arrow = desktop.until_frame(lambda _: True).crop(x - 6, y - 6, 12, 12).data
    warm = any(red - blue > 65 for red, _, blue in zip(arrow[0::3], arrow[1::3], arrow[2::3]))
    assert warm == enabled, f"Save As chevron enabled style: {warm}, expected {enabled}"


def save_without_files(desktop, folder, region_size, copied, children):
    desktop.step("destination browsing is disabled without Files; Save still writes once")
    log_position = desktop.log.stat().st_size
    center = (710, 365, 500, 300)
    untouched = desktop.until_frame(lambda _: True).crop(*center)
    rail_click(desktop, 748)
    desktop.key("Ctrl+Shift+s")
    x, y = rail_point(700, 492)
    desktop.pointer(f"move {x} {y}", "button right down", "button right up")
    location = (*rail_point(390, 390), 125, 21)
    closed = desktop.until_frame(lambda _: True).crop(*location)

    with deadline("Standalone Options or capture did not stay visible"):
        rail_click(desktop, 639, 451)
        configured = desktop.region(location, lambda frame: frame.max_difference(closed) > 40)
        rail_click(desktop, 622, 397)
        desktop.golden(location, configured)
        crop_for_review(desktop, "standalone-options", (0, 0, 1920, 1080))
        desktop.key("Escape")
        desktop.golden(location, closed)
        desktop.golden(center, untouched)

    assert not children()
    assert_save_as_state(desktop, enabled=False)
    crop_for_review(desktop, "standalone-direct-save", (0, 0, 1920, 1080))

    with exported(folder, region_size, expected_bytes=copied, review=(desktop, "standalone")):
        rail_click(desktop, 700)

    assert b'app_id=Some("files")' not in desktop.log.read_bytes()[log_position:]
    screenshot_result(desktop, "standalone-save-result")
