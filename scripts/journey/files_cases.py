"""Browse and operate on files in a private home."""

import os
import subprocess
import sys
from collections import deque
from contextlib import contextmanager
from pathlib import Path

from directory_events import CREATE, DELETE, MODIFY, MOVED_FROM, MOVED_TO, DirectoryEvents
from files_drag_trash import FOCUS, click, drag_files, seed_trash, trash_cases
from files_fixture import (
    APPIMAGE_RGB,
    EXECUTABLE_RGB,
    corrupt_archive,
    fixture_appimages,
    fixture_icon_theme,
    fixture_png,
)
from files_scroll import scroll_retained_rows
from files_views import edit_path, inspect_views
from launch_survival import install_run_app, keep_run_app
from shell_cases import changed


CONTENT = (430, 90, 580, 280)
SIDEBAR = (110, 75, 235, 440)
DIALOG = (650, 310, 620, 420)
ROW = (600, 113)
CARD = (73, 51, 102)
ACCENT = (18, 102, 170)


def open_row(desktop, directory, listed, *, row=0):
    desktop.key("Home", *(["Down"] * row), "Return")
    listed(directory)


def open_home_folder(desktop, directory, listed, *, row=0):
    desktop.key("Alt+Home")
    listed(desktop.home)
    open_row(desktop, directory, listed, row=row)


def open_screenshots(desktop, folder, listed):
    click(desktop, 170, 160)
    listed(folder.parent)
    desktop.key("F6")
    open_row(desktop, folder, listed)


def run_files(desktop, folder, listed, trace):
    image = folder / "A.AppImage"
    script = folder / "B.sh"
    image.write_text("#!/bin/sh\n: > .image-ran\n")
    image.chmod(0o600)
    script.write_text("#!/bin/sh\n: > .script-ran\n")
    script.chmod(0o700)
    open_row(desktop, folder, listed)

    desktop.step("double-click an executable script and run an AppImage from its menu")

    with DirectoryEvents(folder, CREATE) as events:
        desktop.pointer(
            "move 600 147",
            "button left down",
            "button left up",
            "button left down",
            "button left up",
        )
        wait_for(events, folder / ".script-ran")
        click(desktop, *ROW, "right")
        trace(b"files-menu-ready")
        desktop.key("Return")
        wait_for(events, folder / ".image-ran")
        trace(b"files-keyboard-main")

    assert image.stat().st_mode & 0o777 == 0o700
    script.unlink()
    image.unlink()


def appearance(desktop, area):
    return desktop.until_frame(lambda _: True).crop(*area)


def wait_for(events, path):
    assert any(name == os.fsencode(path.name) for name in events.names(timeout=5)), path


def inspect_menu(desktop):
    desktop.step("inspect file context card and aligned hover")
    x, y = ROW
    rect = (x - 5, y, 317, 225)
    desktop.pointer("move 120 380")
    baseline = appearance(desktop, rect)
    click(desktop, x, y, "right")
    card = desktop.region(rect, lambda area: area.pixel(225, 14) == CARD)
    assert card.pixel(0, 87) == baseline.pixel(0, 87)
    assert card.pixel(9, 87) != baseline.pixel(9, 87)
    assert any(card.pixel(x, y) != CARD for x in range(297, 316) for y in range(61, 80))
    desktop.pointer("move 800 317")
    hover = desktop.region(rect, lambda area: area.pixel(205, 204) == ACCENT)
    assert hover.pixel(205, 34) == CARD
    desktop.step("open and close the Open With chooser")
    desktop.key("Home", "Down", "Return")
    changed(desktop, rect, hover)
    desktop.key("Escape")
    desktop.pointer("move 120 380")
    clear = (rect[0], rect[1] + 45, rect[2], rect[3] - 45)
    desktop.golden(clear, baseline.crop(0, 45, clear[2], clear[3]), tolerance=2)


def browse(desktop, folder, thumbnail, listed):
    desktop.step("browse Pictures and bookmark Screenshots")
    desktop.region(SIDEBAR, lambda shot: bytes((236, 21, 161)) * 6 in shot.data)
    open_screenshots(desktop, folder, listed)
    bookmarks = desktop.home / "config/gtk-3.0"
    bookmarks.mkdir(exist_ok=True)

    with DirectoryEvents(bookmarks, CREATE | MODIFY | MOVED_TO) as events:
        desktop.key("Ctrl+d")
        wait_for(events, bookmarks / "bookmarks")

    assert folder.as_uri() in (bookmarks / "bookmarks").read_text()

    desktop.step("switch file views and see image pixels in the grid thumbnail")
    desktop.key("Ctrl+2")
    desktop.region(CONTENT, lambda shot: bytes((235, 21, 161)) * 8 in shot.data)
    desktop.key("Ctrl+1", "Home")
    assert thumbnail.stat().st_mode & 0o777 == 0o600


def operate(desktop, folder, image, target, listed, trace):
    desktop.step("inspect properties and move screenshot to Trash")
    before = appearance(desktop, DIALOG)
    click(desktop, *ROW)
    desktop.key("Alt+Return")
    changed(desktop, DIALOG, before)
    desktop.key("Escape")

    with DirectoryEvents(folder, DELETE | MOVED_FROM) as events:
        desktop.key("Home", "code111")
        wait_for(events, image)

    trace(b"files-op-done kind=trash status=ok")

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Ctrl+z")
        wait_for(events, image)

    trace(b"files-op-done kind=undo status=ok")
    assert image.read_bytes() == fixture_png()
    assert image.stat().st_mode & 0o777 == 0o600
    desktop.key("F5")
    listed(folder)

    desktop.step("rename screenshot")
    renamed = folder / "renamed.png"

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Home", "F2")
        desktop.text("renamed")
        desktop.key("Return")
        wait_for(events, renamed)

    # The filesystem event can precede Files applying the operation reply.
    trace(b"files-op-done kind=rename status=ok")
    assert renamed.read_bytes() == fixture_png()
    assert not image.exists()
    desktop.key("F5")
    listed(folder)

    desktop.step("copy and cut through the Files clipboard")
    desktop.key("Home", "Ctrl+c")
    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/uri-list").strip() == renamed.as_uri().encode()
    open_home_folder(desktop, target, listed)
    copied = target / renamed.name

    with DirectoryEvents(target, MOVED_TO | CREATE) as events:
        desktop.key("Ctrl+v")
        wait_for(events, copied)

    assert copied.read_bytes() == fixture_png()
    desktop.key("F5")
    listed(target)
    desktop.key("Home", "Ctrl+x")
    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/uri-list").strip() == copied.as_uri().encode()
    open_screenshots(desktop, folder, listed)
    renamed.unlink()

    with DirectoryEvents(folder, MOVED_TO | CREATE) as events:
        desktop.key("Ctrl+v")
        wait_for(events, renamed)

    assert renamed.read_bytes() == fixture_png()
    assert not copied.exists()
    trace(b"files-op-done kind=move status=ok")
    desktop.key("F5")
    listed(folder)


def context_menu(desktop, trace):
    x, y = ROW
    bounds = (x + 12, y + 14, 312, 180)
    baseline = appearance(desktop, bounds)
    click(desktop, x, y, "right")
    trace(b"files-menu-ready")
    changed(desktop, bounds, baseline)


def archives(desktop, folder, isolated, broken, listed, trace):
    desktop.step("compress a screenshot and extract it in a different folder")
    context_menu(desktop, trace)
    before = appearance(desktop, DIALOG)
    desktop.key("End", "Return")
    trace(b"files-compress-dialog")
    changed(desktop, DIALOG, before)
    desktop.key("Ctrl+a")
    desktop.text("bundle")
    archive = folder / "bundle.zip"

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Return")
        wait_for(events, archive)

    copied = isolated / archive.name
    copied.write_bytes(archive.read_bytes())
    open_home_folder(desktop, isolated, listed)

    with DirectoryEvents(isolated, CREATE | MOVED_TO) as events:
        desktop.key("Home", "Return")
        wait_for(events, isolated / "renamed.png")

    trace(b"files-op-done kind=extract ")
    assert (isolated / "renamed.png").read_bytes() == fixture_png()

    desktop.step(
        "show the error for an invalid archive",
        rules=(
            ("app", "Could not extract: .*", "The malformed archive is expected to fail"),
            (
                "action",
                "file operation failed: bsdtar: Error exit delayed from previous errors",
                "The archive payload has an invalid checksum",
            ),
        ),
    )
    open_home_folder(desktop, broken, listed, row=2)
    before = appearance(desktop, DIALOG)
    desktop.key("Home", "Return")
    trace(b"files-op-error ")
    changed(desktop, DIALOG, before)
    desktop.key("Right", "Return")
    trace(b"files-op-done kind=extract")


def removable(desktop, images, listed, trace):
    desktop.step("show a removable device in the sidebar")
    open_home_folder(desktop, images, listed, row=1)
    baseline = appearance(desktop, SIDEBAR)
    peer_script = Path(__file__).with_name("files_udisks_peer.py").resolve()
    command = [sys.executable, peer_script, desktop.env["DBUS_SYSTEM_BUS_ADDRESS"]]
    env = desktop.env | {"PYTHONPATH": os.pathsep.join(sys.path)}

    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE) as peer:
        try:
            assert peer.stdout.readline() == b"ready\n"
            trace(b"files-devices rows=", b" managed=1")
            changed(desktop, SIDEBAR, baseline)
            desktop.step("open flash dialog and cancel before choosing a drive")
            before = appearance(desktop, DIALOG)
            context_menu(desktop, trace)
            desktop.key("End", "Return")
            trace(b"files-flash-image bytes=1024")
            changed(desktop, DIALOG, before)
            desktop.key("Escape")
            desktop.golden(DIALOG, before, tolerance=12)
        finally:
            if peer.poll() is None:
                peer.terminate()

            peer.wait(timeout=10)


def files(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    folder.mkdir(parents=True, exist_ok=True)
    target = desktop.home / "00-Copies"
    target.mkdir()
    image = folder / "shot.png"
    image.write_bytes(fixture_png())
    image.chmod(0o600)
    images = desktop.home / "01-Images"
    images.mkdir()
    (images / "installer.iso").write_bytes(bytes(1024))
    broken = desktop.home / "02-Broken"
    broken.mkdir()
    corrupt_archive(broken / "broken.zip")
    appimages = desktop.home / "03-AppImages"
    fixture_appimages(appimages)
    install_run_app(desktop.home)
    fixture_icon_theme(desktop.home / ".icons/Papirus-Dark")
    config = desktop.home / "files-journey.conf"
    config.write_text(
        "files {\n translucent = yes\n extract-here = flat\n folders-first = yes\n}\n"
        "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n"
        f" separator = #715a8b\n card = #315677\n focus = #{FOCUS.hex()}\n}}\n"
    )
    marker = desktop.home / "archiver-ready"
    env = desktop.env | {"WM_FILES_TRACE": "1", "WM_FILES_TRACE_ARCHIVER_READY": str(marker)}
    trash = seed_trash(env)
    desktop.step("launch Files")

    with (
        DirectoryEvents(desktop.home, CREATE) as events,
        subprocess.Popen(
            ["files", "--config", str(config), str(desktop.home)], env=env, stderr=subprocess.PIPE
        ) as process,
    ):
        recent = deque(maxlen=8)

        def trace(*parts):
            try:
                for line in process.stderr:
                    if not line.startswith((b"files-frame ", b"files-presented", b"files-idle ")):
                        recent.append(line.rstrip())

                    if all(part in line for part in parts):
                        return
            except TimeoutError as error:
                error.add_note(f"Expected Files trace {parts!r}, recent events {list(recent)!r}")
                raise

            raise AssertionError(f"Files exited before tracing {parts!r}")

        def listed(path):
            trace(b"files-listed ", b'path="' + os.fsencode(path) + b'"')

        try:
            desktop.mapped(rb'app_id=Some\("files"\)')
            listed(desktop.home)
            wait_for(events, marker)
            trace(b"files-symbols-ready")
            edit_path(desktop, trace, FOCUS)
            trash_cases(desktop, trash, listed, trace)
            drag_files(desktop, listed, trace)
            inspect_views(desktop, trace)
            run_files(desktop, target, listed, trace)
            desktop.step("see the embedded AppImage icon and malformed AppImage fallback")
            open_home_folder(desktop, appimages, listed, row=3)
            desktop.region((240, 97, 360, 34), lambda shot: bytes(APPIMAGE_RGB) * 8 in shot.data)
            desktop.region((240, 131, 360, 34), lambda shot: bytes(EXECUTABLE_RGB) * 8 in shot.data)
            browse(desktop, folder, image, listed)
            inspect_menu(desktop)
            operate(desktop, folder, image, target, listed, trace)
            archives(desktop, folder, target, broken, listed, trace)
            removable(desktop, images, listed, trace)
            keep_run_app(desktop, open_home_folder, listed, process)
        finally:
            process.terminate()
            process.wait(timeout=10)

    scroll_retained_rows(desktop, target / "scroll", config)
