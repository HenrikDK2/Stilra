"""Browse and operate on files in a private home."""

import os
import subprocess
import sys
from collections import deque
from contextlib import contextmanager
from pathlib import Path

from directory_events import CREATE, DELETE, MODIFY, MOVED_FROM, MOVED_TO, DirectoryEvents
from files_breadcrumb import edit_path, expand_path_field, inspect_breadcrumb, seed_path_expansion
from files_details import inspect_details
from files_drag_trash import (
    FOCUS,
    click,
    confirm_frame,
    drag_files,
    seed_trash,
    trash_button,
    trash_cases,
)
from files_fixture import (
    APPIMAGE_RGB,
    EXECUTABLE_RGB,
    corrupt_archive,
    fixture_appimages,
    fixture_icon_theme,
    fixture_png,
)
from files_launch import install_mime_apps, verify_default, install_run_app, keep_run_app, run_files
from files_properties import desktop_entry, fixture as fixture_properties, inspect_properties
from files_scroll import scroll_retained_rows
from files_views import (
    context_menu,
    inspect_grid_pitch,
    inspect_menu,
    inspect_views,
    inspect_zoom,
    rename_text,
)
from shell_cases import changed


CONTENT = (430, 90, 580, 280)
SIDEBAR = (110, 75, 235, 440)
DIALOG = (650, 310, 620, 420)
ROW = (600, 113)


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


def appearance(desktop, area):
    return desktop.until_frame(lambda _: True).crop(*area)


def wait_for(events, path):
    assert any(name == os.fsencode(path.name) for name in events.names(timeout=5)), path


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
    desktop.step("move screenshot to Trash")
    click(desktop, *ROW)

    with DirectoryEvents(folder, DELETE | MOVED_FROM) as events:
        desktop.key("Home", "code111")
        wait_for(events, image)

    trace(b"files-op-done kind=trash status=ok")
    desktop.step("see Empty return after moving a file to Trash")
    trace(b"files-trash label=Trash (1)")
    x, y = trash_button(desktop)
    click(desktop, x - 65, y, "right")
    trace(b"files-menu-ready")
    confirm_frame(
        desktop, "Trash menu did not offer Empty Trash", lambda: desktop.key("End", "Return")
    )
    desktop.key("Escape")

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
        rename_text(desktop, trace)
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


def archives(desktop, folder, isolated, broken, listed, trace):
    desktop.step("compress a screenshot and extract it in a different folder")
    context_menu(desktop, ROW, trace)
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
            context_menu(desktop, ROW, trace)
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
    target, sample = fixture_properties(desktop.home)
    desktop_entry(desktop)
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
    options = "files {\n translucent = yes\n extract-here = flat\n folders-first = yes\n}\n"
    fixture_theme = (
        "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n"
        f" separator = #715a8b\n card = #315677\n focus = #{FOCUS.hex()}\n}}\n"
    )
    config.write_text(options + fixture_theme)
    marker = desktop.home / "archiver-ready"
    env = desktop.env | {
        "WM_FILES_TRACE": "1",
        "WM_FILES_TRACE_ARCHIVER_READY": str(marker),
        "WM_TEST_TIME_SCALE": "4",
    }
    env.pop("XDG_DOWNLOAD_DIR", None)
    expansion = seed_path_expansion(desktop.home, env["XDG_CONFIG_HOME"])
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
                        return line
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
            original_config = config.read_text()
            dialog_config = original_config.replace("translucent = yes", "translucent = no")
            config.write_text(dialog_config.replace("#493366", "#493366d9"))
            trace(b"files-config-reloaded")
            trash_cases(desktop, trash, listed, trace)
            config.write_text(original_config)
            trace(b"files-config-reloaded")
            expand_path_field(desktop, expansion, listed, trace)
            inspect_breadcrumb(desktop, listed)
            drag_files(desktop, listed, trace)
            inspect_views(desktop, trace)
            config.write_text(options)
            trace(b"files-config-reloaded")
            inspect_properties(desktop, target, sample, listed, trace, open_row)
            config.write_text(options + fixture_theme)
            trace(b"files-config-reloaded")
            install_mime_apps(desktop)
            inspect_zoom(desktop)
            inspect_grid_pitch(desktop, listed)
            inspect_details(desktop, target, listed, open_row)
            run_files(desktop, target, listed, trace)
            desktop.step("see the embedded AppImage icon and malformed AppImage fallback")
            open_home_folder(desktop, appimages, listed, row=3)
            desktop.region((240, 97, 360, 48), lambda shot: bytes(APPIMAGE_RGB) * 8 in shot.data)
            desktop.region((240, 145, 360, 48), lambda shot: bytes(EXECUTABLE_RGB) * 8 in shot.data)
            browse(desktop, folder, image, listed)
            inspect_menu(desktop, ROW, trace)
            verify_default(desktop, image, trace)
            operate(desktop, folder, image, target, listed, trace)
            archives(desktop, folder, target, broken, listed, trace)
            removable(desktop, images, listed, trace)

            if "WM_PROFILE" in desktop.env:
                from profile_services import retain_thumbnails

                open_screenshots(desktop, folder, listed)
                retain_thumbnails(desktop, process.pid, folder, listed, trace)

            keep_run_app(desktop, open_home_folder, listed, process)
        finally:
            process.terminate()
            process.wait(timeout=10)

    scroll_retained_rows(desktop, target / "scroll", config)
