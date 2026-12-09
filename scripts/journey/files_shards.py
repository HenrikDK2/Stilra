"""Independent Files journey shards, each run in a fresh window over the shared fixture."""

import shutil

from files_appimage_icons import inspect_appimage_icons
from files_artwork import inspect_appimage_properties
from files_breadcrumb import check_mouse_history, edit_path, expand_path_field, inspect_breadcrumb
from files_cases import ROW, archives, operate
from files_details import inspect_details, resize_details, resize_sidebar
from files_drag_trash import FOCUS, drag_files, open_path, trash_cases
from files_feedback import discard_old_frames
from files_fixture import VIEWER_COLORS, fixture_png
from files_folder_sizes import inspect_folder_sizes
from files_grid_caption import inspect_caption
from files_launch import (
    file_window,
    install_mime_apps,
    keep_run_app,
    run_files,
    verify_default,
    verify_image_viewer,
)
from files_open import open_home_folder, open_row, open_screenshots
from files_properties import inspect_properties
from files_removable import capture_removable
from files_sidebar import browse, inspect_shipped_sidebar, inspect_sidebar_empty
from files_submenu import inspect_submenu_hover
from files_views import inspect_grid_pitch, inspect_menu, inspect_views
from files_viewer_restart import verify_restarts
from files_zoom import inspect_zoom


def sidebar_shard(desktop, s):
    """Sidebar, path field, Trash, breadcrumb, drag and views."""
    config, options, theme, trace, listed = s.config, s.options, s.theme, s.trace, s.listed
    check_mouse_history(desktop, s.folder, s.images, trace)
    config.write_text(options.replace("translucent = yes", "translucent = no"))
    trace(b"files-config-reloaded")
    inspect_shipped_sidebar(desktop, s.trash, listed)
    config.write_text(s.stable_options + theme)
    trace(b"files-config-reloaded")
    edit_path(desktop, trace, FOCUS)
    original_config = config.read_text()
    dialog_config = (options + theme).replace("translucent = yes", "translucent = no")
    config.write_text(dialog_config.replace("#493366", "#493366d9"))
    trace(b"files-config-reloaded")
    inspect_sidebar_empty(desktop, s.trash, listed)
    trash_cases(desktop, s.trash, listed, trace)
    config.write_text(original_config)
    trace(b"files-config-reloaded")
    expand_path_field(desktop, s.expansion, listed, trace)
    inspect_breadcrumb(desktop, listed)
    drag_files(desktop, listed, trace)
    inspect_views(desktop, trace, listed)


def viewer_shard(desktop, s):
    """Viewer, Properties, sizes, zoom, Details and Run."""
    config, stable_options, trace, listed = s.config, s.stable_options, s.trace, s.listed
    folder, image, target = s.folder, s.image, s.target
    config.write_text(stable_options)
    trace(b"files-config-reloaded")
    open_path(desktop, folder, listed)
    verify_image_viewer(desktop, listed, trace, config, stable_options)
    open_path(desktop, desktop.home, listed)
    inspect_properties(desktop, target, s.sample, listed, trace, open_row)
    inspect_folder_sizes(desktop, listed, config, stable_options + s.theme, trace)
    install_mime_apps(desktop)
    discard_old_frames(desktop)
    inspect_zoom(desktop, listed)
    inspect_grid_pitch(desktop, listed)
    inspect_caption(desktop, listed)
    inspect_details(desktop, target, listed, open_row)
    run_files(desktop, target, listed, trace)
    open_home_folder(desktop, s.appimages, listed, row=3)
    inspect_appimage_properties(desktop, trace)

    if "WM_PROFILE" in desktop.env:
        from profile_services import retain_thumbnails

        open_screenshots(desktop, folder, listed)
        retain_thumbnails(desktop, s.process.pid, folder, listed, trace)

    keep_run_app(desktop, open_home_folder, listed, s.process)


def appimage_icons_shard(desktop, s):
    """Embedded icons of every AppImage layout in Grid and List."""
    s.config.write_text(s.stable_options)
    s.trace(b"files-config-reloaded")
    inspect_appimage_icons(desktop, s.listed)


def operations_shard(desktop, s):
    """Bookmarks, menus, Open With, file operations, archives and removables."""
    config, trace, listed = s.config, s.trace, s.listed
    folder, image, target = s.folder, s.image, s.target
    # The fixture config, stable options plus theme, matches what the viewer shard reaches here.
    # Properties removes the aggregate fixture folder; Home must select the first file.
    shutil.rmtree(target / "entries")
    install_mime_apps(desktop)
    discard_old_frames(desktop)

    def animations(enabled):
        # Journey configs disable animations; the sidebar gap needs them.
        value = "on" if enabled else "off"
        config.write_text(s.options + f"animations = {value}\n" + s.theme)
        trace(b"files-config-reloaded")

    browse(desktop, folder, image, listed, open_row, animations)
    discard_old_frames(desktop)
    inspect_menu(desktop, ROW, trace)
    inspect_submenu_hover(desktop, ROW, trace)
    verify_default(desktop, image, trace, config, listed)
    operate(desktop, folder, image, target, listed, trace)
    archives(desktop, folder, target, s.broken, s.gate, listed, trace)
    open_home_folder(desktop, s.images, listed, row=1)
    capture_removable(desktop, ROW, s.images, listed, trace)


def restart_shard(desktop, s):
    """Restarted windows: viewer restarts, Details and sidebar resizing."""
    # The image viewer navigation folder and explicit image default the viewer shard creates.
    folder = desktop.home / ".viewer-navigation"
    folder.mkdir()

    for index, color in enumerate(VIEWER_COLORS, start=1):
        (folder / f"{index}.png").write_bytes(fixture_png(color))

    install_mime_apps(desktop)
    verify_restarts(desktop, s.env, s.config, s.options + s.theme, file_window)
    resize_details(desktop, s.env, s.config, file_window)
    resize_sidebar(desktop, s.env, s.config, file_window)
