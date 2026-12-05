"""Archive extraction through a private Files window."""

import io
import os
import shutil
import struct
import subprocess as sp
import sys
import tarfile
import zlib
from tempfile import TemporaryDirectory
from pathlib import Path

from files_app_flow import CONFIG, files_session
from files_ops_flow import done
from flow_session import line
from panel_fixture import Pointer


def archiver():
    tool = shutil.which("bsdtar")

    if tool is None:
        print("skip: bsdtar not on PATH (devshell package libarchive)")

    return tool


def make_archive(tool, home, name, entries):
    source = home.parent / "archive-source"
    source.mkdir(exist_ok=True)

    if name.endswith(".rar"):
        make_stored_rar(home / name, source, entries)
        return

    sp.run([tool, "-a", "-cf", home / name, "-C", source, *entries], check=True)


def make_stored_rar(path, source, entries):
    """Write RAR4 headers for plain files without compression."""

    def header(kind, flags, body=b""):
        data = struct.pack("<BHH", kind, flags, 7 + len(body)) + body
        return struct.pack("<H", zlib.crc32(data) & 0xFFFF) + data

    with path.open("wb") as stream:
        stream.write(b"Rar!\x1a\x07\0")
        stream.write(header(0x73, 0, bytes(6)))

        for name in entries:
            data = (source / name).read_bytes()
            encoded = os.fsencode(name)
            metadata = struct.pack(
                "<IIBIIBBHI",
                len(data),
                len(data),
                3,
                zlib.crc32(data),
                0x58210000,
                20,
                0x30,
                len(encoded),
                0o100644,
            )
            stream.write(header(0x74, 0x8000, metadata + encoded))
            stream.write(data)

        stream.write(header(0x7B, 0x4000))


def extract_ready(app, state="ok"):
    seen = [line(app.stderr, rb"files-ready|files-archiver (ok|missing)") for _ in range(2)]
    assert any(event.startswith(b"files-ready") for event in seen)
    assert any(event.startswith(f"files-archiver {state}".encode()) for event in seen)


def extract_format(suffix):
    tool = archiver()

    if tool is None:
        return

    def prepare(home):
        source = home.parent / "archive-source"
        source.mkdir()
        (source / "first").write_text("one")
        (source / "second").write_text("two")
        make_archive(tool, home, "bundle." + suffix, ["first", "second"])
        (home / ("bundle." + suffix)).rename(home / "bundle.data")

    with files_session(prepare=prepare) as (display, app, home, _):
        extract_ready(app)
        display.send("Down", "Return")
        done(app, "extract")
        assert (home / "bundle.data (2)" / "first").read_text() == "one"
        assert (home / "bundle.data (2)" / "second").read_text() == "two"
        display.send("Ctrl+z")
        done(app, "undo")
        assert not (home / "bundle.data (2)").exists()


def files_extract_conflict():
    tool = archiver()

    if tool is None:
        return

    def prepare(home):
        source = home.parent / "archive-source"
        source.mkdir()
        (source / "folder").mkdir()
        (source / "folder" / "file").write_text("incoming")
        (source / "folder" / "outside").symlink_to("/etc")
        (home / "folder").mkdir()
        (home / "folder" / "file").write_text("existing")
        make_archive(tool, home, "tree.tar.gz", ["folder"])

    with files_session(prepare=prepare) as (display, app, home, _):
        extract_ready(app)
        display.send("Down", "Down", "Return")
        line(app.stderr, b"files-op-conflict")
        display.send("m")
        line(app.stderr, b"files-op-conflict")
        display.send("k")
        done(app, "extract")
        assert (home / "folder" / "file").read_text() == "existing"
        assert (home / "folder" / "file (2)").read_text() == "incoming"
        assert not (home / "folder" / "outside").is_symlink()
        assert not list(home.glob(".*.extract-*"))
        display.send("Ctrl+z")
        done(app, "undo")
        assert (home / "folder" / "file").read_text() == "existing"
        assert not (home / "folder" / "file (2)").exists()


def files_extract_guard():
    if archiver() is None:
        return

    def prepare(home):
        with tarfile.open(home / "unsafe.tar", "w") as archive:
            member = tarfile.TarInfo("../outside")
            member.size = 3
            archive.addfile(member, io.BytesIO(b"bad"))

    with files_session(prepare=prepare) as (display, app, home, _):
        extract_ready(app)
        display.send("Down", "Return")
        line(app.stderr, b"files-op-error Unsafe or unreadable archive listing")
        assert not (home.parent / "outside").exists()
        assert not list(home.glob(".*.extract-*"))


def files_extract_to():
    tool = archiver()

    if tool is None:
        return

    def prepare(home):
        (home / "bundle").mkdir()
        source = home.parent / "archive-source"
        source.mkdir()
        (source / "payload").write_text("content")
        make_archive(tool, home, "bundle.zip", ["payload"])

    with files_session(prepare=prepare) as (display, app, home, _):
        extract_ready(app)
        display.send("Down", "Down", "Shift+Return")
        line(app.stderr, b"files-extract-destination")
        display.send("Return")
        done(app, "extract")
        assert (home / "bundle" / "payload").read_text() == "content"


def write_program(path, body):
    path.write_text(f"#!{sys.executable}\n{body}")
    path.chmod(0o700)


def files_extract_cancel():
    def prepare(home):
        (home / "navigate").mkdir()
        (home / "work.zip").write_bytes(b"PK\x03\x04")
        os.mkfifo(home.parent / "running")
        os.mkfifo(home.parent / "hold")
        write_program(
            home.parent / "archiver",
            """
import os
import sys
from pathlib import Path

if sys.argv[1] == "-tvf":
    print("-rw-r--r--  0 owner group 4 Dec 5 01:00 partial")
else:
    target = Path(sys.argv[sys.argv.index("-C") + 1])
    (target / "partial").write_text("test")
    root = Path(__file__).parent
    (root / "running").write_text(str(os.getpid()))
    (root / "hold").read_text()
""",
        )

    with TemporaryDirectory() as root:
        home = Path(root) / "home"
        config = CONFIG + f'files {{\n    archiver = "{home.parent / "archiver"}"\n}}\n'

        with files_session(prepare=prepare, config=config, home=home) as (display, app, home, _):
            extract_ready(app)
            display.send("Down", "Down", "Return")

            with (home.parent / "running").open() as ready:
                pid = int(ready.read())

            display.send("Up", "Return")
            line(app.stderr, rb"files-listed n=0\b")
            pointer = Pointer(display)
            pointer.click((640, 784))
            pointer.click((760, 493))
            done(app, "extract", "cancel")
            assert not Path(f"/proc/{pid}").exists()
            assert not list(home.glob(".*.extract-*"))
            assert not (home / "partial").exists()


def files_rar_fallback():
    def prepare(home):
        (home / "data.rar").write_bytes(b"Rar!\x1a\x07\0")
        write_program(
            home.parent / "unrar",
            """
import sys
from pathlib import Path

if sys.argv[1] == "lb":
    print("item")
elif sys.argv[1] == "x":
    assert "-o-" in sys.argv and "-y" in sys.argv and "-p-" in sys.argv
    (Path(sys.argv[-1]) / "item").write_text("RAR fallback")
else:
    raise SystemExit(2)
""",
        )

    with TemporaryDirectory() as root:
        bindir = Path(root)
        home = bindir / "home"
        env = {"PATH": f"{bindir}:{os.environ['PATH']}"}
        config = CONFIG + "files {\n    archiver = /bin/false\n}\n"

        with files_session(config=config, prepare=prepare, app_env=env, home=home) as (
            display,
            app,
            _,
            _,
        ):
            extract_ready(app)
            display.send("Down", "Return")
            done(app, "extract")
            assert (home / "data" / "item").read_text() == "RAR fallback"


def files_archiver_missing():
    def prepare(home):
        (home / "data.zip").write_bytes(b"PK\x03\x04")

    with files_session(
        config=CONFIG + "files {\n    archiver = /nonexistent\n}\n", prepare=prepare
    ) as (
        display,
        app,
        _,
        _,
    ):
        extract_ready(app, "missing")
        Pointer(display).click((300, 103), button="right")
        line(app.stderr, b"files-archive-menu enabled=false")
        line(app.stderr, b"files-archiver-missing Install libarchive")


def named_flows():
    return {
        "files-extract-zip": lambda: extract_format("zip"),
        "files-extract-tar": lambda: extract_format("tar"),
        "files-extract-tar-gz": lambda: extract_format("tar.gz"),
        "files-extract-tar-xz": lambda: extract_format("tar.xz"),
        "files-extract-tar-bz2": lambda: extract_format("tar.bz2"),
        "files-extract-tar-zst": lambda: extract_format("tar.zst"),
        "files-extract-7z": lambda: extract_format("7z"),
        "files-extract-rar": lambda: extract_format("rar"),
        "files-extract-conflict": files_extract_conflict,
        "files-extract-guard": files_extract_guard,
        "files-extract-to": files_extract_to,
        "files-extract-cancel": files_extract_cancel,
        "files-archiver-missing": files_archiver_missing,
        "files-rar-fallback": files_rar_fallback,
    }
