"""Open files with another application and inspect file properties."""

import os
import select
import signal
from contextlib import suppress

from files_app_flow import files_session
from flow_session import line, lines_with_log, scratch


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


def files_app_log_after_close():
    with scratch() as root:
        control = root / "control"
        events = root / "events"
        script = root / "writer"
        os.mkfifo(control)
        os.mkfifo(events)
        script.write_text(
            "#!/bin/sh\n"
            f'exec 3<"{control}" 4>"{events}"\n'
            'printf "%s\\n" "$$" >&4\n'
            "read -r request <&3 || exit 1\n"
            "printf 'after Files exited\\n' >&2 || exit 2\n"
            "printf 'running\\n' >&4\n"
            "read -r request <&3\n"
        )
        script.chmod(0o700)

        def prepare(home):
            data = home.parent / "app-data"
            (data / "mime").mkdir(parents=True)
            (data / "applications").mkdir()
            (data / "mime/globs2").write_text("90:text/x-log-test:*.log-test\n")
            (data / "applications/Writer.desktop").write_text(
                f'[Desktop Entry]\nType=Application\nName=Writer\nExec="{script}" %f\n'
                "MimeType=text/x-log-test;\n"
            )
            config = home.parent / "app-config"
            config.mkdir()
            (config / "mimeapps.list").write_text(
                "[Default Applications]\ntext/x-log-test=Writer.desktop;\n"
            )
            (home / "file.log-test").touch()
            logs = home.parent / "app-state/stilra/logs/apps"
            logs.mkdir(parents=True)

            with (logs / "Writer.log").open("wb") as stream:
                stream.truncate(2 * 1024 * 1024 + 1)

            (logs / "Writer.log.1").write_text("previous")
            (logs / "Writer.log.2").write_text("oldest")

        with (
            os.fdopen(os.open(control, os.O_RDWR), "wb", buffering=0) as commands,
            os.fdopen(os.open(events, os.O_RDWR), "rb") as replies,
            files_session(prepare=prepare, app_env={"XDG_DATA_DIRS": "/nonexistent"}) as (
                display,
                app,
                home,
                _,
            ),
        ):
            line(app.stderr, b"files-ready")
            display.send("Down", "Return")
            pid = int(line(replies, rb"^[0-9]+$"))
            pidfd = os.pidfd_open(pid)

            try:
                display.send("Alt+F4")
                assert app.wait(timeout=2) == 0
                commands.write(b"write\n")
                ready, _, _ = select.select([replies, pidfd], [], [], 2)
                assert ready == [replies], "Writer exited or stalled after Files closed"
                line(replies, rb"^running$")
                assert not select.select([pidfd], [], [], 0)[0]
                logs = home.parent / "app-state/stilra/logs/apps"
                assert (logs / "Writer.log").read_text() == "after Files exited\n"
                assert (logs / "Writer.log.1").stat().st_size == 2 * 1024 * 1024 + 1
                assert (logs / "Writer.log.2").read_text() == "previous"
                commands.write(b"quit\n")
                assert select.select([pidfd], [], [], 2)[0]
            finally:
                with suppress(ProcessLookupError):
                    signal.pidfd_send_signal(pidfd, signal.SIGKILL)

                os.close(pidfd)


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
        "files-app-log-after-close": files_app_log_after_close,
        "files-properties": files_properties,
        "files-trash-error": files_trash_error,
    }
