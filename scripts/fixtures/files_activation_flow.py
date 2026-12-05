"""Cold FileManager1 activation on a private session bus."""

import os
import select
import signal
import subprocess as sp
from pathlib import Path

from flow_session import BIN, line, session
from panel_fixture import panel_config
from private_bus import private_bus

FILE_MANAGER = "org.freedesktop.FileManager1"
FILES_DATA = Path(__file__).resolve().parents[2] / "packages/file-manager/files/data"


def file_manager_call(display, method, *uris):
    return sp.run(
        [
            "busctl",
            "--address=" + display.env["DBUS_SESSION_BUS_ADDRESS"],
            "call",
            FILE_MANAGER,
            "/org/freedesktop/FileManager1",
            FILE_MANAGER,
            method,
            "ass",
            str(len(uris)),
            *uris,
            "",
        ],
        env=display.env,
        capture_output=True,
    )


def files_activation():
    size = "800x600"
    config = "panel = off\n" + panel_config()
    env = {"WM_BENCH_SIZE": size, "WM_FILES_TRACE": "1"}

    with session("--size", size, config=config, env=env) as display:
        share = display.path / "share"
        services = share / "dbus-1/services"
        services.mkdir(parents=True)
        service = f"{FILE_MANAGER}.service"
        template = (FILES_DATA / service).read_text()
        (services / service).write_text(template.replace("@bindir@", str(BIN)))
        home = display.path / "home"
        folder = home / "cold activation"
        folder.mkdir(parents=True)
        (folder / "entry").touch()
        display.env.update(
            HOME=str(home),
            XDG_DATA_HOME=str(share),
            XDG_DATA_DIRS=str(share),
            XDG_CACHE_HOME=str(display.path / "cache"),
        )
        address = display.env["DBUS_SESSION_BUS_ADDRESS"]
        read_fd, write_fd = os.pipe()

        with (
            os.fdopen(read_fd, "rb") as trace,
            os.fdopen(write_fd, "wb") as diagnostics,
            private_bus(
                display.path,
                address,
                config=display.env.get("DBUS_TEST_SESSION_CONFIG"),
                env=display.env,
                stderr=diagnostics,
            ),
        ):
            result = file_manager_call(display, "ShowFolders", folder.as_uri())
            assert result.returncode == 0, result.stderr

            owner = sp.check_output(
                [
                    "busctl",
                    "--address=" + address,
                    "call",
                    "org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "GetConnectionUnixProcessID",
                    "s",
                    FILE_MANAGER,
                ],
                env=display.env,
            )
            pid_fd = os.pidfd_open(int(owner.split()[1]))

            try:
                events = set()

                while len(events) < 2:
                    trace_line = line(trace, rb"^files-(listed|ready)\b")
                    event = trace_line.split()[0]

                    if event == b"files-listed":
                        assert (
                            b"files-listed n=1 " in trace_line and b"cold activation" in trace_line
                        )

                    events.add(event)

                display.send("Ctrl+w")
                select.select([pid_fd], [], [])
            finally:
                try:
                    signal.pidfd_send_signal(pid_fd, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                finally:
                    os.close(pid_fd)
