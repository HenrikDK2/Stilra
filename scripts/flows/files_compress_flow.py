"""Drive archive creation through the file manager menu."""

import os
import shutil
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import CONFIG, files_session
from files_ops_flow import done
from flow_session import line
from panel_fixture import Pointer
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


def files_compress():
    tool = shutil.which("bsdtar")

    if tool is None:
        print("skip: bsdtar not on PATH (devshell package libarchive)")
        return

    def prepare(home):
        (home / "input").mkdir()
        (home / "input" / "@payload").write_text("data")
        (home / "input" / "link").symlink_to("@payload")
        (home / "input.zip").write_text("existing")

    config = CONFIG + (
        "files {\n"
        "    compress-level {\n        zip = 0\n        gzip = 1\n        xz = 0\n    }\n"
        "}\n"
    )

    with compression_session(config=config, prepare=prepare) as (
        display,
        app,
        home,
        config_path,
        wait_for_archiver,
    ):
        pointer = Pointer(display)

        for index, suffix in enumerate(FORMATS):
            if index:
                # The previous archive saved its format and triggered an archiver lookup.
                wait_for_archiver()

            open_compression(display, app, pointer)

            if index:
                display.send("Tab", "Right")

            display.send("Return")
            done(app, "compress")
            archive = home / ("input (2).zip" if index == 0 else f"input.{suffix}")
            members = subprocess.check_output([tool, "-tf", archive], text=True).splitlines()
            assert {name.removeprefix("./").rstrip("/") for name in members} == {
                "input",
                "input/@payload",
                "input/link",
            }
            verbose = subprocess.check_output([tool, "-tvf", archive], text=True)
            assert "link -> @payload" in verbose
            assert f"    compress-format = {suffix}\n}}" in config_path.read_text()
            display.send("Ctrl+z")
            done(app, "undo")
            assert not archive.exists()
            assert (home / "input.zip").read_text() == "existing"


def files_compress_cancel():
    def prepare(home):
        (home / "input").write_text("data")
        os.mkfifo(home.parent / "running")
        os.mkfifo(home.parent / "hold")
        tool.write_text(f"""#!{sys.executable}
import os
import sys
from pathlib import Path

target = Path(sys.argv[sys.argv.index("-f") + 1])
target.write_text("partial")
root = Path(__file__).parent
(root / "running").write_text(str(os.getpid()))
(root / "hold").read_text()
""")
        tool.chmod(0o700)

    with TemporaryDirectory() as root:
        parent = Path(root)
        tool = parent / "archiver"
        config = CONFIG + f'files {{\n    archiver = "{tool}"\n}}\n'

        with compression_session(config=config, prepare=prepare, home=parent / "home") as (
            display,
            app,
            home,
            _,
            _,
        ):
            pointer = Pointer(display)
            open_compression(display, app, pointer)
            display.send("Return")

            with (parent / "running").open() as ready:
                pid = int(ready.read())

            pointer.click((640, 784))
            pointer.click((760, 493))
            done(app, "compress", "cancel")
            assert not Path(f"/proc/{pid}").exists()
            assert sorted(path.name for path in home.iterdir()) == ["input"]


def named_flows():
    return {
        "files-compress": files_compress,
        "files-compress-cancel": files_compress_cancel,
    }
