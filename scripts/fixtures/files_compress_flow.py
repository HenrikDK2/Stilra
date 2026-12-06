"""Drive archive creation through the file manager menu."""

from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import files_session
from flow_session import line
from directory_events import CREATE, DirectoryEvents

FORMATS = ("zip", "tar.gz", "tar.xz", "tar")


def traces(app, *patterns):
    while patterns:
        event = line(app.stderr, b"|".join(patterns))
        patterns = [pattern for pattern in patterns if pattern not in event]


@contextmanager
def compression_session(**options):
    with TemporaryDirectory(prefix="files-archiver-") as root:
        marker = Path(root) / "ready"

        with DirectoryEvents(root, CREATE) as events:
            names = events.names()

            def wait_for_archiver():
                try:
                    for name in names:
                        if name == b"ready":
                            marker.unlink()
                            return
                except TimeoutError as error:
                    error.add_note("waiting for the Files archiver readiness marker")
                    raise

            env = {"WM_FILES_TRACE_ARCHIVER_READY": str(marker), "WAYLAND_DEBUG": "client"}

            with files_session(app_env=env, **options) as (display, app, home, config):
                traces(app, b"files-ready", b"files-listed n=")
                wait_for_archiver()
                yield display, app, home, config, wait_for_archiver


def open_compression(display, app, pointer):
    pointer.run("move 300 103", "button right down")
    line(app.stderr, b"files-menu-ready")
    pointer.run("button right up")
    display.send("End", "Return")
    line(app.stderr, b"files-compress-dialog")
    line(app.stderr, rb"<- wl_keyboard@\d+\.enter,")
