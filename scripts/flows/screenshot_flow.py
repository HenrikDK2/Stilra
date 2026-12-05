"""Exercise the compositor's optional screenshot companion on a private output."""

import shutil
import struct
import subprocess as sp

from directory_events import MOVED_TO, DirectoryEvents
from flow_session import BIN, HELPER, line, scratch, session
from picker_flow import read_png
from pointer_flows import pointer_stream


ENV = {"WAYLAND_DEBUG": "server", "WM_TEST_SHARE_DIRECT": "deny"}


def open_editor(s):
    s.send("Print")
    line(s.wm.stderr, rb'get_layer_surface.*"screenshot"')
    line(s.wm.stderr, rb"wl_surface.*\.attach[, (]")


def select(s, top=120):
    pointer = pointer_stream(s, line, BIN)
    pointer("drag", "left", 75, top)
    pointer("move", 225, top + 75)
    pointer("button", "left", "up")

    return pointer


def folder(s):
    path = s.path / "pictures/Screenshots"
    path.mkdir(parents=True)

    return path


def assert_png(path, events, size):
    name = next(name.decode() for name in events.names() if name.endswith(b".png"))
    header = (path / name).read_bytes()[:24]
    assert header[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR", header
    assert struct.unpack(">II", header[16:]) == size, header

    return path / name


def save():
    with session(env=ENV) as s:
        path = folder(s)

        with DirectoryEvents(path, MOVED_TO) as events:
            open_editor(s)
            pointer = select(s, 75)
            s.send("Shift+Right", "Right", *(["Tab"] * 8), "Return")
            pointer("drag", "left", 110, 99)
            pointer("move", 190, 99)
            pointer("button", "left", "up")
            s.send("Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+S")
            png = assert_png(path, events, (151, 75))
            width, _, pixels = read_png(png)
            index = (24 * width + (150 - 76)) * 3
            assert pixels[index : index + 3] == bytes((255, 181, 71))

        s.finish()


def copy():
    with session(env=ENV) as s:
        listener = s.process([HELPER, "control-wlr", "listen"], stderr=sp.PIPE)
        line(listener.stderr, b"control ready")
        open_editor(s)
        select(s)
        s.send("Ctrl+C")
        line(listener.stderr, b"control selection image/png png")
        s.finish()
        assert not (s.path / "pictures/Screenshots").exists()


def cancel():
    with session(env=ENV) as s:
        path = folder(s)
        open_editor(s)
        select(s)
        s.send("Escape")
        line(s.wm.stderr, rb"zwlr_layer_surface_v1.*\.destroy[, (]")
        s.finish()
        assert not list(path.iterdir())


def full():
    with session(env=ENV) as s:
        path = folder(s)

        with DirectoryEvents(path, MOVED_TO) as events:
            s.send("Shift+Print")
            assert_png(path, events, (320, 240))

        s.finish()


def window():
    with session(env=ENV) as s:
        s.client(120)
        path = folder(s)

        with DirectoryEvents(path, MOVED_TO) as events:
            open_editor(s)
            pointer = pointer_stream(s, line, BIN)
            pointer("drag", "left", 164, 24)
            pointer("button", "left", "up")
            pointer("move", 160, 120)
            s.send("Return")
            line(s.wm.stderr, rb"toplevel_image_capture_source_manager_v1.*\.create_source")
            line(s.wm.stderr, rb"ext_image_copy_capture_frame_v1.*\.ready")
            s.send("Ctrl+S")
            assert_png(path, events, (324, 244))

        s.finish()


def output():
    with session("--outputs", "2", env={**ENV, "WM_BENCH_SIZE": "640x240"}) as s:
        path = folder(s)

        with DirectoryEvents(path, MOVED_TO) as events:
            open_editor(s)
            line(s.wm.stderr, rb"wl_surface.*\.attach[, (]")
            pointer = pointer_stream(s, line, BIN)
            pointer("drag", "left", 550, 24)
            pointer("button", "left", "up")
            pointer("move", 460, 120)
            s.send("Return", "Ctrl+S")
            assert_png(path, events, (320, 240))

        s.finish()


def save_as():
    with session(env=ENV) as s:
        default = folder(s)
        path = default.parent / "Other"
        path.mkdir()

        with DirectoryEvents(path, MOVED_TO) as events:
            open_editor(s)
            select(s)
            s.send("Ctrl+Shift+S", "BackSpace")
            pointer = pointer_stream(s, line, BIN)
            pointer("drag", "left", 70, 125)
            pointer("button", "left", "up")
            s.send("Return")
            assert_png(path, events, (150, 75))

        s.finish()
        assert not list(default.iterdir())


def missing():
    with scratch("screenshot-missing-") as install:
        wm = install / "wm"
        shutil.copy(BIN / "wm", wm)

        with session(env={"PATH": str(install)}, wm=wm) as s:
            s.send("Print", "Shift+Print")
            trace = s.finish()
            assert not any(event[0].startswith("capture-") for event in trace)
            assert b"screenshot" not in s.wm.stderr.read()
            assert not (s.path / "pictures").exists()
