"""Verify configured custom menu actions and editor discovery with hostile paths."""

import os
from pathlib import Path

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents
from files_drag_trash import click, open_path
from launch_survival import launched_foot
from visuals import deadline


def install_editor(desktop, visible=False):
    # Hidden unless `visible`; Files finds a hidden one through the configured `editor` ID.
    command = desktop.home / ".editor-command"
    command.write_text(f'echo "$1" > "{desktop.home}/.editor"\nexec /bin/sh\n')
    apps = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    hidden = "" if visible else "NoDisplay=true\n"
    names = (("journey-editor", "Journey Editor"), ("journey-editor-b", "Journey Editor B"))

    for app, name in names[: 2 if visible else 1]:
        (apps / f"{app}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName={name}\n{hidden}"
            f"Exec=foot -a {app} -- /bin/sh {command} %f\n"
            "Categories=TextEditor;\n"
        )


def remove_editors(desktop):
    apps = Path(desktop.env["XDG_DATA_HOME"]) / "applications"

    for app in ("journey-editor", "journey-editor-b"):
        (apps / f"{app}.desktop").unlink(missing_ok=True)


def verify_custom_menu(desktop, config, folder_back, listed, trace):
    install_editor(desktop)
    desktop.step("run a custom action on a path with spaces and shell characters")
    folder = desktop.home / "Spaced $(touch pwned); folder"
    folder.mkdir()
    item = folder / "it's a file.txt"
    item.write_text("custom")
    script = desktop.home / ".custom-command"
    # Rename into place so one event announces the complete file.
    script.write_text(
        f'printf "%s\\n" "$@" > "{desktop.home}/.custom-tmp" && '
        f'mv "{desktop.home}/.custom-tmp" "{desktop.home}/.custom"\n'
    )
    original = config.read_text()
    config.write_text(
        original
        + "files {\n action spaced {\n  label = Journey custom\n"
        + f"  command = /bin/sh {script} %f %d %n 100%%\n }}\n"
        + " menu {\n  file = spaced edit\n }\n}\n"
    )
    trace(b"files-config-reloaded")
    open_path(desktop, folder, listed)
    marker = desktop.home / ".custom"

    with DirectoryEvents(desktop.home, MOVED_TO) as events:
        click(desktop, 600, 113, "right")
        trace(b"files-menu-ready")
        desktop.key("Home", "Return")
        assert os.fsencode(marker.name) in events.names(timeout=5)

    assert marker.read_text().splitlines() == [str(item), str(folder), item.name, "100%"]
    assert not (folder / "pwned").exists() and not (desktop.home / "pwned").exists()

    desktop.step("open the same path with spaces in the configured editor")
    editor = desktop.home / ".editor"
    editor.unlink(missing_ok=True)

    def editor_row():
        click(desktop, 600, 113, "right")
        trace(b"files-menu-ready")
        desktop.key("Home", "Down", "Return")

    with DirectoryEvents(desktop.home, CREATE | MODIFY | MOVED_TO) as events:
        with launched_foot(desktop, "journey-editor", editor_row):
            assert os.fsencode(editor.name) in events.names(timeout=5)
            assert editor.read_text().strip() == str(item)

    folder_editors(desktop, config, original, folder, listed, trace)
    config.write_text(original)
    trace(b"files-config-reloaded")
    open_path(desktop, folder_back, listed)


def folder_editors(desktop, config, original, folder, listed, trace):
    sub = folder / "sub $dir"
    sub.mkdir()
    desktop.key("F5")
    listed(folder)
    editor = desktop.home / ".editor"
    only = "files {\n menu {\n  folder = edit\n  background = edit\n }\n}\n"

    def edit_row(spot, button="right", submenu=False):
        def trigger():
            click(desktop, *spot, button)
            trace(b"files-menu-ready")
            desktop.key("Home", "Return")

            if submenu:
                trace(b"files-menu-ready", b"child=true")
                desktop.key("Return")

        return trigger

    desktop.step("open a folder and the current folder in the single configured editor")
    config.write_text(original + only)
    trace(b"files-config-reloaded")

    for spot in ((600, 113), (900, 600)):
        editor.unlink(missing_ok=True)

        with DirectoryEvents(desktop.home, CREATE | MODIFY | MOVED_TO) as events:
            with launched_foot(desktop, "journey-editor", edit_row(spot)):
                assert os.fsencode(editor.name) in events.names(timeout=5)
                assert editor.read_text().strip() == str(sub if spot[1] == 113 else folder)

    desktop.step("choose between two installed editors from the folder and background menus")
    install_editor(desktop, visible=True)
    config.write_text(original + only + "files {\n editor = auto\n}\n")
    trace(b"files-config-reloaded")

    for spot in ((600, 113), (900, 600)):
        editor.unlink(missing_ok=True)

        with DirectoryEvents(desktop.home, CREATE | MODIFY | MOVED_TO) as events:
            with launched_foot(desktop, "journey-editor", edit_row(spot, submenu=True)):
                assert os.fsencode(editor.name) in events.names(timeout=5)
                assert editor.read_text().strip() == str(sub if spot[1] == 113 else folder)

    remove_editors(desktop)
