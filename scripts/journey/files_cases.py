"""Browse and operate on files in a private home."""

import os

from directory_events import CREATE, DELETE, MODIFY, MOVED_FROM, MOVED_TO, DirectoryEvents
from files_breadcrumb import edit_path, expand_path_field, inspect_breadcrumb, seed_path_expansion
from files_details import inspect_details, resize_details
from files_feedback import (
    capture_archive_progress,
    capture_conflict,
    check_extract_feedback,
    check_operation_error,
    check_places_feedback,
    cursor_capture,
    hover_and_cancel,
)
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
    companion_conflict,
    APPIMAGE_RGB,
    EXECUTABLE_RGB,
    corrupt_archive,
    fixture_appimages,
    fixture_archiver,
    fixture_icon_theme,
    fixture_png,
    fixture_properties,
    fixture_properties_desktop_entry,
    fixture_theme,
    hold_archive,
)
from files_grid_caption import inspect_caption
from files_launch import (
    file_window,
    install_mime_apps,
    verify_default,
    install_run_app,
    keep_run_app,
    run_files,
)
from files_properties import inspect_properties
from files_removable import capture_removable
from files_scroll import scroll_retained_rows
from files_sidebar import (
    inspect_sidebar,
    inspect_sidebar_empty,
    inspect_shipped_sidebar,
)
from files_views import (
    context_menu,
    inspect_grid_pitch,
    inspect_menu,
    inspect_views,
    inspect_zoom,
    verify_view_restart,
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
    check_places_feedback(desktop, lambda: listed(folder.parent))

    desktop.key("F6")
    open_row(desktop, folder, listed)
    bookmarks = desktop.home / "config/gtk-3.0"
    bookmarks.mkdir(exist_ok=True)

    with DirectoryEvents(bookmarks, CREATE | MODIFY | MOVED_TO) as events:
        desktop.key("Ctrl+d")
        wait_for(events, bookmarks / "bookmarks")

    assert folder.as_uri() in (bookmarks / "bookmarks").read_text()
    inspect_sidebar(desktop, folder, bookmarks / "bookmarks", listed)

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
    trace(b"files-op-done kind=copy status=ok")

    with companion_conflict(folder, target):
        open_screenshots(desktop, folder, listed)
        desktop.key("Home", "Shift+Down", "Ctrl+c")
        trace(b"files-clipboard set")
        open_home_folder(desktop, target, listed)
        capture_conflict(desktop, trace)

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


def archives(desktop, folder, isolated, broken, gate, listed, trace):
    desktop.step("compress a screenshot and extract it in a different folder")
    context_menu(desktop, ROW, trace)
    before = appearance(desktop, DIALOG)
    desktop.key("End", "Return")
    trace(b"files-compress-dialog")
    changed(desktop, DIALOG, before)

    for x in (960, 1075, 1190, 1305):
        hover_and_cancel(desktop, (x, 572), (1100, 480))

    for x in (1030, 1240):
        hover_and_cancel(desktop, (x, 645), (1100, 480))

    desktop.key("Ctrl+a")
    desktop.text("bundle")
    archive = folder / "bundle.zip"

    with DirectoryEvents(folder, MOVED_TO) as events:
        with hold_archive(gate) as archive_opened:
            frame = desktop.until_frame(lambda _: True)
            click(desktop, 1240, 645)
            archive_opened()
            capture_archive_progress(desktop, frame)

        wait_for(events, archive)

    copied = isolated / archive.name
    copied.write_bytes(archive.read_bytes())
    open_home_folder(desktop, isolated, listed)

    desktop.step("see extraction destination and folder browser actions")
    context_menu(desktop, ROW, trace)
    check_extract_feedback(desktop, ROW, trace)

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
    check_operation_error(desktop)
    trace(b"files-op-done kind=extract")


@cursor_capture
def files(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    folder.mkdir(parents=True, exist_ok=True)
    target, sample = fixture_properties(desktop.home)
    fixture_properties_desktop_entry(desktop)
    image = folder / "shot.png"
    image.write_bytes(fixture_png())
    image.chmod(0o600)
    images = desktop.home / "01-Images"
    images.mkdir()
    (images / "installer.iso").write_bytes(b"Files journey disk image\n".ljust(1024, b"\0"))
    broken = desktop.home / "02-Broken"
    broken.mkdir()
    corrupt_archive(broken / "broken.zip")
    appimages = desktop.home / "03-AppImages"
    fixture_appimages(appimages)
    install_run_app(desktop.home)
    fixture_icon_theme(desktop.home / ".icons/Papirus-Dark")
    config = desktop.home / "files-journey.conf"
    archiver, gate = fixture_archiver(desktop.home)
    options = (
        "files {\n translucent = yes\n extract-here = flat\n folders-first = yes\n"
        f" archiver = {archiver}\n}}\n"
    )
    theme = fixture_theme(FOCUS)
    config.write_text(options + theme)
    marker = desktop.home / "archiver-ready"
    env = desktop.env | {
        "WM_FILES_TRACE": "1",
        "WM_FILES_TRACE_ARCHIVER_READY": str(marker),
        "WM_TEST_TIME_SCALE": "4",
    }
    env.pop("XDG_DOWNLOAD_DIR", None)
    env.pop("WM_TEST_ANIMATIONS", None)
    expansion = seed_path_expansion(desktop.home, env["XDG_CONFIG_HOME"])
    trash = seed_trash(env)

    with (
        DirectoryEvents(desktop.home, CREATE) as events,
        file_window(desktop, desktop.home, env, config) as (process, trace, listed),
    ):
        wait_for(events, marker)
        trace(b"files-symbols-ready")
        config.write_text(options.replace("translucent = yes", "translucent = no"))
        trace(b"files-config-reloaded")
        inspect_shipped_sidebar(desktop, trash, listed)
        config.write_text(options + theme)
        trace(b"files-config-reloaded")
        edit_path(desktop, trace, FOCUS)
        original_config = config.read_text()
        dialog_config = original_config.replace("translucent = yes", "translucent = no")
        config.write_text(dialog_config.replace("#493366", "#493366d9"))
        trace(b"files-config-reloaded")
        inspect_sidebar_empty(desktop, trash, listed)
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
        config.write_text(options + theme)
        trace(b"files-config-reloaded")
        install_mime_apps(desktop)
        inspect_zoom(desktop, listed)
        inspect_grid_pitch(desktop, listed)
        inspect_caption(desktop, listed)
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
        archives(desktop, folder, target, broken, gate, listed, trace)
        open_home_folder(desktop, images, listed, row=1)
        capture_removable(desktop, ROW, images, listed, trace)

        if "WM_PROFILE" in desktop.env:
            from profile_services import retain_thumbnails

            open_screenshots(desktop, folder, listed)
            retain_thumbnails(desktop, process.pid, folder, listed, trace)

        keep_run_app(desktop, open_home_folder, listed, process)

    verify_view_restart(desktop, env, config, options + theme, file_window)
    resize_details(desktop, env, config, file_window)
    scroll_retained_rows(desktop, target / "scroll", config)
