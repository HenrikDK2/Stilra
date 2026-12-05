"""Drive archive creation through the file manager menu."""

import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import CONFIG, files_session
from files_ops_flow import done
from flow_session import line
from panel_fixture import Pointer

FORMATS = ("zip", "tar.gz", "tar.xz", "tar")


def traces(app, *patterns):
    while patterns:
        event = line(app.stderr, b"|".join(patterns))
        patterns = [pattern for pattern in patterns if pattern not in event]


def archiver_ready(app):
    traces(app, b"files-ready", b"files-listed n=", b"files-archiver ok")


def open_compression(display, app, pointer):
    pointer.run("move 300 103", "button right down")
    line(app.stderr, b"files-menu-ready")
    pointer.run("button right up")
    display.send("End", "Return")
    line(app.stderr, b"files-compress-dialog")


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

    with files_session(config=config, prepare=prepare) as (display, app, home, config_path):
        archiver_ready(app)
        pointer = Pointer(display)

        for index, suffix in enumerate(FORMATS):
            open_compression(display, app, pointer)

            if index:
                display.send("Tab", "Right")

            display.send("Return")
            traces(app, b"files-op-done kind=compress status=ok", b"files-archiver ok")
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

        with files_session(config=config, prepare=prepare, home=parent / "home") as (
            display,
            app,
            home,
            _,
        ):
            archiver_ready(app)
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
