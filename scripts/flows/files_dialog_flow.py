"""Open files with another application and inspect file properties."""

import signal

from files_app_flow import files_session
from flow_session import line, lines_with_log


def files_open_with():
    def prepare(home):
        data = home.parent / "app-data"
        config = home.parent / "app-config"
        (data / "mime").mkdir(parents=True)
        (data / "applications").mkdir()
        config.mkdir()
        (home / "file one.s13").touch()
        (home / "file two.s14").touch()
        (data / "mime/globs2").write_text("90:text/x-s13:*.s13\n90:text/x-s14:*.s14\n")

        for app in ("Default", "Second"):
            (data / f"applications/{app}.desktop").write_text(
                f"[Desktop Entry]\nType=Application\nName={app}\n"
                f"Exec=/bin/echo {app} %f\nMimeType=text/x-s13;\n"
            )

        (config / "mimeapps.list").write_text(
            "[Default Applications]\ntext/x-s13=Absent.desktop;Default.desktop;\n"
            "[Removed Associations]\ntext/x-s13=Second.desktop;\n"
        )

    env = {
        "XDG_DATA_DIRS": "/nonexistent",
        "XDG_CONFIG_DIRS": "/nonexistent",
        "XDG_CURRENT_DESKTOP": "Fixture",
        "WAYLAND_DEBUG": "client",
    }

    with files_session(prepare=prepare, app_env=env) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Return")
        line(app.stderr, rb"category=launch .*\bDefault\b.*msg=exit status: 0$")
        display.send("Down", "Return")
        line(app.stderr, rb"files-open-with mime=text/x-s14 handlers=0")
        line(app.stderr, rb"<- xdg_popup@\d+\.configure,")
        display.send("Return", "s", "Down", "Return", "Down", "Return")
        lines_with_log(
            app.stderr,
            rb"category=launch .*\bSecond\b.*msg=exit status: 0$",
            b"files-default-saved",
        )
        app.send_signal(signal.SIGTERM)
        assert app.wait(timeout=2) == 0
        logs = home.parent / "app-state/stilra/logs/apps"
        assert (logs / "Default.log").read_text() == f"Default {home / 'file one.s13'}\n"
        assert (logs / "Second.log").read_text() == f"Second {home / 'file two.s14'}\n"
        defaults = home.parent / "app-config/mimeapps.list"
        assert "text/x-s14=Second.desktop;" in defaults.read_text()


def files_properties():
    def prepare(home):
        folder = home / "folder" / "nested"
        folder.mkdir(parents=True)
        (home / "folder").chmod(0o750)
        (folder / "item").write_bytes(b"abc")

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "Alt+Return")
        line(app.stderr, b"files-properties bytes=3 files=1 folders=1 mode=750")
        (home / "folder/nested/item").write_bytes(b"abcdef")
        line(app.stderr, b"files-properties bytes=6 files=1 folders=1 mode=750")
        display.send("Escape")


def files_trash_error():
    def prepare(home):
        (home / "shot.png").touch(mode=0o600)
        trash = home.parent / "app-data" / "Trash"
        (trash / "info").mkdir(parents=True)
        (trash / "info").chmod(0o777)

    with files_session(prepare=prepare) as (display, app, home, _):
        line(app.stderr, b"files-ready")
        display.send("Down", "code111")
        line(app.stderr, rb"files-op-error .*Unsafe Trash directory")
        line(app.stderr, rb"category=app .*Could not trash: .*Unsafe Trash directory")
        assert (home / "shot.png").exists()
        line(app.stderr, b"files-presented")
        display.send("Tab", "Tab", "Return")
        line(app.stderr, b"files-op-done kind=trash status=cancel")


def named_flows():
    return {
        "files-open-with": files_open_with,
        "files-properties": files_properties,
        "files-trash-error": files_trash_error,
    }
