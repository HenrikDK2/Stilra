"""Verify configured custom menu actions and editor discovery with hostile paths."""

import os

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents
from files_drag_trash import click, open_path
from launch_survival import launched_foot
from visuals import deadline


def install_editor(desktop):
    # Hidden from chooser lists; Files finds it through the configured `editor` ID.
    command = desktop.home / ".editor-command"
    command.write_text(f'echo "$1" > "{desktop.home}/.editor"\nexec /bin/sh\n')
    apps = os.path.join(desktop.env["XDG_DATA_HOME"], "applications")

    with open(os.path.join(apps, "journey-editor.desktop"), "w") as entry:
        entry.write(
            "[Desktop Entry]\nType=Application\nName=Journey Editor\nNoDisplay=true\n"
            f"Exec=foot -a journey-editor -- /bin/sh {command} %f\n"
            "Categories=TextEditor;\n"
        )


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

    desktop.step("open the same path with spaces in the discovered editor")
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

    config.write_text(original)
    trace(b"files-config-reloaded")

    open_path(desktop, folder_back, listed)
