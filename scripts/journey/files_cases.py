"""Browse and operate on files in a private home."""

import os
from types import SimpleNamespace

import captures
from directory_events import CREATE, DELETE, MOVED_FROM, MOVED_TO, DirectoryEvents
from files_artwork import inspect_appimage_properties
from files_breadcrumb import (
    check_mouse_history,
    edit_path,
    expand_path_field,
    inspect_breadcrumb,
    seed_path_expansion,
)
from files_capture_tour import tour
from files_create import create_file
from files_details import inspect_details, resize_details, resize_sidebar
from files_drag_trash import (
    FOCUS,
    click,
    confirm_frame,
    drag_files,
    open_path,
    seed_trash,
    trash_button,
    trash_cases,
)
from files_feedback import (
    capture_archive_progress,
    capture_conflict,
    check_extract_feedback,
    check_operation_error,
    cursor_capture,
    discard_old_frames,
    hover_and_cancel,
)
from files_fixture import (
    companion_conflict,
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
from files_folder_sizes import inspect_folder_sizes
from files_grid_caption import inspect_caption
from files_grid_names import grid_names
from files_launch import (
    file_window,
    install_mime_apps,
    install_run_app,
    keep_run_app,
    run_files,
    verify_default,
    verify_image_viewer,
)
from files_modal import above, buttons, card_frame, content, logical
from files_open import open_home_folder, open_row, open_screenshots
from files_properties import inspect_properties
from files_removable import capture_removable
from files_scroll import scroll_retained_rows
from files_sidebar import (
    browse,
    inspect_shipped_sidebar,
    inspect_sidebar_empty,
)
from files_submenu import inspect_submenu_hover
from files_video_thumbnail import inspect_video_thumbnail
from files_viewer_restart import verify_restarts
from files_views import (
    context_menu,
    inspect_grid_pitch,
    inspect_menu,
    inspect_views,
    rename_text,
)
from files_zoom import inspect_zoom
from shell_cases import changed

DIALOG = (650, 310, 620, 420)
ROW = (600, 113)


def appearance(desktop, area):
    return desktop.until_frame(lambda _: True).crop(*area)


def wait_for(events, path):
    assert any(name == os.fsencode(path.name) for name in events.names(timeout=5)), path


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
    create_file(desktop, folder, listed, trace)


def archives(desktop, folder, isolated, broken, gate, listed, trace):
    desktop.step("compress a screenshot and extract it in a different folder")
    context_menu(desktop, ROW, trace)
    before = appearance(desktop, DIALOG)
    desktop.key("End", "Return")
    trace(b"files-compress-dialog")
    changed(desktop, DIALOG, before)
    shown, card = card_frame(desktop, "Compress dialog did not open")
    captures.capture(shown, "dialog-compress")
    away = above(card)
    # Summary 20, gap 12, then the 32 px name row ending in the 96 px suffix.
    field = content(card, 32, 32)
    hover_and_cancel(desktop, (field[0] + field[2] - logical(48), field[1] + field[3] // 2), away)
    cancel, create = buttons(card, ["Cancel", "Compress"])

    for point in (cancel, create):
        hover_and_cancel(desktop, point, away)

    desktop.key("Ctrl+a")
    desktop.text("bundle")
    archive = folder / "bundle.zip"

    with DirectoryEvents(folder, MOVED_TO) as events:
        with hold_archive(gate) as archive_opened:
            frame = desktop.until_frame(lambda _: True)
            click(desktop, *create)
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
def files(desktop, shard):
    """Seed the shared Files fixture, then run one shard from files_shards."""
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
        f" archiver = {archiver}\n editor = journey-editor.desktop\n}}\n"
    )
    theme = fixture_theme(FOCUS)
    stable_options = options + "animations = off\n"
    config.write_text(stable_options + theme)
    marker = desktop.home / "archiver-ready"
    env = desktop.env | {
        "WM_FILES_TRACE": "1",
        "WM_FILES_TRACE_ARCHIVER_READY": str(marker),
        "WM_TEST_TIME_SCALE": "4",
    }
    env.pop("XDG_DOWNLOAD_DIR", None)
    env.pop("WM_TEST_ANIMATIONS", None)
    expansion = seed_path_expansion(desktop.home, env["XDG_CONFIG_HOME"])
    # Only the sidebar shard counts the seeded items; later shards start with an empty Trash.
    trash = seed_trash(env) if shard.__name__ == "sidebar_shard" else None

    if captures.scaled_variant():
        desktop.step("skip the Files checks measured at 1.15 in a scale capture variant")
        tour(desktop, env, config, file_window)
        inspect_video_thumbnail(desktop, env, config, file_window)
        grid_names(desktop, env, config, file_window)
        return

    if shard.__name__ == "viewer_shard":
        inspect_video_thumbnail(desktop, env, config, file_window)

    if shard.__name__ == "restart_shard":
        shard(desktop, SimpleNamespace(**locals()))
        return

    with (
        DirectoryEvents(desktop.home, CREATE) as events,
        file_window(desktop, desktop.home, env, config) as (process, trace, listed),
    ):
        wait_for(events, marker)
        trace(b"files-symbols-ready")
        shard(desktop, SimpleNamespace(**locals()))

    if shard.__name__ == "sidebar_shard":
        config.write_text(stable_options + theme)
        grid_names(desktop, env, config, file_window)

    if shard.__name__ == "sidebar_shard" and captures.enabled():
        # Match the scale variants, which tour with the starting config.
        tour(desktop, env, config, file_window)
