"""Session lock flows: lock client, input isolation, auth and crash behavior."""

import os
import select
import signal
import stat
import subprocess as sp
from pathlib import Path

from jeepney import DBusAddress, HeaderFields, new_method_return, new_signal
from jeepney.bus_messages import message_bus
from jeepney.fds import FileDescriptor
from jeepney.io.blocking import open_dbus_connection

from capture_flow import Capture
from capture_window_flow import SharedWindow, WindowCapture
from flow_session import BIN, HELPER, line, scratch, session
from frame_pixels import Frame
from picker_flow import bus
from screencopy_flow import Screencopy
from session_io import recorded_frames
from share_portal import portal_session

CLIENT = 200

# Stands in for unix_chkpwd: password and NUL on stdin, exit 0 for the right one.
FAKE_HELPER = """#!/usr/bin/env python3
import sys
sys.exit(0 if sys.stdin.buffer.read().rstrip(b"\\0") == b"secret" else 1)
"""

# Bound to Super+L: runs the lock screen with its stdout on a FIFO the flow reads.
LAUNCHER = """#!/bin/sh
exec "{lock}" > "{fifo}"
"""

CORNERS = ((5, 5), (315, 5), (5, 235), (315, 235))


def executable(path, text):
    path.write_text(text)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)

    return path


def lock_env(directory):
    helper = executable(directory / "chkpwd", FAKE_HELPER)

    return {
        "LOCK_HELPER": str(helper),
        "LOCK_USER": "tester",
        "LOCK_WALLPAPER": str(directory / "none"),
        "PATH": f"{BIN}:{os.environ['PATH']}",
    }


def lock_client(s):
    """The lock screen with stdout piped; its lines tell `locked`, `drawn`, `denied`."""
    return s.process([BIN / "lock"], stdout=sp.PIPE, stderr=sp.PIPE)


def wait_drawn(p):
    line(p.stdout, rb"^locked$")
    line(p.stdout, rb"^drawn$")


def lock_suspend_fingerprint():
    login = DBusAddress("/org/freedesktop/login1", interface="org.freedesktop.login1.Manager")
    device = DBusAddress(
        "/net/reactivated/Fprint/Device/0", interface="net.reactivated.Fprint.Device"
    )

    with (
        scratch() as directory,
        bus() as address,
        open_dbus_connection(address, enable_fds=True) as peer,
    ):
        for name in ("org.freedesktop.login1", "net.reactivated.Fprint"):
            assert peer.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        def receive(member):
            call = peer.receive(timeout=2)
            assert call.header.fields.get(HeaderFields.member) == member, call

            return call

        env = dict(
            lock_env(directory),
            DBUS_SYSTEM_BUS_ADDRESS=address,
            WM_TEST_LOGIND="1",
            WM_TEST_IDLE=None,
            WM_TEST_COMPANIONS=None,
            WM_TEST_TIME_SCALE="1000",
        )
        config = (
            "panel = off\nwallpaper = off\n"
            "idle {\n dim = off\n lock = off\n screen-off = off\n suspend = 100s\n}\n"
        )

        with session(env=env, config=config) as s:
            peer.send(new_method_return(receive("GetSessionByPID"), "o", ("/test/session",)))
            call = receive("Inhibit")
            assert call.body[0] == "sleep" and call.body[-1] == "delay", call.body
            read_fd, write_fd = os.pipe()

            with os.fdopen(read_fd, "rb") as inhibitor, FileDescriptor(write_fd) as fd:
                peer.send(new_method_return(call, "h", (fd,)))
                fd.close()
                suspend = receive("Suspend")
                assert suspend.body == (False,), suspend.body
                assert not select.select([inhibitor], [], [], 0)[0]
                peer.send(new_signal(login, "PrepareForSleep", "b", (True,)))

                for member, signature, body in (
                    ("GetDefaultDevice", "o", (device.object_path,)),
                    ("Claim", None, ()),
                    ("VerifyStart", None, ()),
                ):
                    peer.send(new_method_return(receive(member), signature, body))

                assert select.select([inhibitor], [], [], 2)[0]
                assert inhibitor.read(1) == b""
                peer.send(new_method_return(suspend))

            peer.send(new_signal(login, "PrepareForSleep", "b", (False,)))
            call = receive("Inhibit")
            read_fd, write_fd = os.pipe()

            with os.fdopen(read_fd, "rb"), FileDescriptor(write_fd) as fd:
                peer.send(new_method_return(call, "h", (fd,)))
                peer.send(new_signal(device, "VerifyStatus", "sb", ("verify-match", True)))
                peer.send(new_method_return(receive("VerifyStop")))
                peer.send(new_method_return(receive("Release")))
                rows = s.finish()

    assert ["session-lock", "1"] in rows and ["session-lock", "0"] in rows, rows


def dark_corners(s):
    """Every corner shows the dark lock background, not the window."""
    frame = s.frame()

    for x, y in CORNERS:
        pixel = frame.pixel(x, y)
        assert max(pixel) < 40, (x, y, pixel)


def key_events(client):
    """Keys the client received up to the sentinel (key 44, `z`), which it must get."""
    received = []

    for raw in client.stderr:
        words = raw.decode().split()

        if words == ["release", "44"]:
            return received

        if words[:1] == ["key"] and words[1] != "44":
            received.append(int(words[1]))

    raise AssertionError("client exited before sentinel")


def session_lock():
    with scratch() as directory:
        fifo = directory / "lock-out"
        os.mkfifo(fifo)
        launcher = executable(directory / "launch", LAUNCHER.format(lock=BIN / "lock", fifo=fifo))
        config = f"keybinds {{\n    Mod+L = spawn {launcher}\n}}\n"

        with session(env=lock_env(directory), config=config) as s:
            client = s.client(CLIENT)
            s.pixels(*((x, y, CLIENT) for x, y in CORNERS))

            # Super+L starts the lock screen, which takes the session. The FIFO stays
            # open: the launcher exits with the lock screen, which ends the stream.
            s.send("Super+L")
            out = open(fifo, "rb")
            line(out, rb"^locked$")
            line(out, rb"^drawn$")
            dark_corners(s)

            # Typed keys and shortcuts reach only the lock screen.
            s.send("a", "Return")
            line(out, rb"^denied$")
            s.send("Super+Return")
            dark_corners(s)

            # A second lock client is refused while this one lives.
            second = lock_client(s)
            line(second.stderr, rb"another client holds")
            assert second.wait() == 1

            # The fake helper accepts "secret": the lock screen unlocks and exits.
            s.send("s", "e", "c", "r", "e", "t", "Return")

            assert out.read() == b""
            out.close()
            s.pixels(*((x, y, CLIENT) for x, y in CORNERS))
            s.send("z")
            assert key_events(client) == []
            s.finish()


def session_lock_password():
    with scratch() as directory, session(env=lock_env(directory)) as s:
        client = s.client(CLIENT)
        lock = lock_client(s)
        wait_drawn(lock)
        dark_corners(s)

        # Wrong password: denied, still locked, window input stays hidden.
        s.send("a", "b", "Return")
        line(lock.stdout, rb"^denied$")
        assert lock.poll() is None
        dark_corners(s)

        # Right password unlocks; the window is back and had no keys while locked.
        s.send("s", "e", "c", "r", "e", "t", "Return")
        assert lock.wait() == 0
        s.pixels(*((x, y, CLIENT) for x, y in CORNERS))
        s.send("z")
        assert key_events(client) == []
        s.finish()

    with scratch() as directory:
        env = lock_env(directory)
        env["LOCK_HELPER"] = str(directory / "missing-helper")
        frames_dir = directory / "frames"
        frames_dir.mkdir()
        env["WM_TEST_ANIMATION_FRAMES"] = str(frames_dir)

        with session("--size", "480x480", env=env) as s:
            s.client(CLIENT)
            lock = lock_client(s)
            wait_drawn(lock)
            before = s.frame()
            frames = recorded_frames(frames_dir)
            s.send("a", "Return")

            # The error extends left of the shorter "Checking…" hint.
            area = slice((430 * 480 + 120) * 3, (430 * 480 + 180) * 3)
            for data in frames:
                frame = Frame.parse(data)
                if any(frame.data[area.start + row * 1440 : area.stop + row * 1440]
                       != before.data[area.start + row * 1440 : area.stop + row * 1440]
                       for row in range(20)):
                    break

            frames.close()
            assert lock.poll() is None
            assert max(frame.pixel(5, 5)) < 40


def lock_wallpaper_env(directory):
    env = lock_env(directory)
    wallpaper = directory / "wallpaper.ppm"
    wallpaper.write_bytes(b"P6\n2 1\n255\n\xff\0\0\0\0\xff")
    env["LOCK_WALLPAPER"] = str(wallpaper)

    return env


def session_lock_outputs():
    disabled = "output WM-2 {\n enabled = no\n}\n"

    with (
        scratch() as directory,
        session("--outputs", "2", env=lock_wallpaper_env(directory), config=disabled) as s,
    ):
        lock = s.process([BIN / "lock"], env={"WAYLAND_DEBUG": "1"}, stdout=sp.PIPE, stderr=sp.PIPE)
        wait_drawn(lock)
        line(lock.stderr, rb"<- ext_session_lock_surface_v1@.*\.configure,")
        first = s.frame()
        red, _, blue = first.pixel(5, 5)
        assert red > blue
        red, _, blue = first.pixel(315, 5)
        assert blue > red
        red, _, blue = first.pixel(160, 5)
        assert red > 0 and blue > 0
        config = s.path / "config/stilra/config"

        for settings in ("", disabled, ""):
            config.write_text(settings)

            # The lock's theme setup can also reload config. Wait for the
            # lock surface lifecycle events that follow each output change.
            if settings:
                line(lock.stderr, rb"-> ext_session_lock_surface_v1@.*\.destroy\(")
                assert s.frame().width == 320
            else:
                line(lock.stderr, rb"<- ext_session_lock_surface_v1@.*\.configure,")
                line(lock.stderr, rb"<- wl_buffer@.*\.release,")
                both = s.frame()
                assert both.width == 640
                assert both.pixel(325, 5) == first.pixel(5, 5)

        s.send("s", "e", "c", "r", "e", "t", "Return")
        assert lock.wait() == 0
        s.finish()


def session_lock_capture():
    with scratch() as directory, portal_session(env=lock_env(directory)) as (s, portal):
        SharedWindow(s, CLIENT, plain=True)
        captures = (Capture(s), Screencopy(s, "screencopy-shm"), WindowCapture(s))
        window_pixels = bytes((CLIENT,)) * (32 * 3)

        for capture in captures:
            capture.request()
            assert window_pixels in capture.frame()[1]

        portal.ok("source out output WM-1")
        portal.negotiate("session main out 1 0 0 0")
        portal.cmd("pool main 2")
        portal.ok("arm main 0")
        assert window_pixels in portal.frame("main")[1]

        lock = lock_client(s)
        wait_drawn(lock)
        screen = s.pixels()
        assert window_pixels not in screen

        for capture in captures:
            capture.request()
            _, pixels = capture.frame()
            expected = bytes(len(screen)) if isinstance(capture, WindowCapture) else screen
            assert pixels == expected

        portal.ok("arm main 0")
        assert portal.frame("main")[1] == bytes(len(screen))
        s.send("s", "e", "c", "r", "e", "t", "Return")
        assert lock.wait() == 0

        portal.ok("arm main 0")
        assert window_pixels in portal.frame("main")[1]
        s.finish()


def session_lock_layout():
    with scratch() as directory:
        keymap = directory / "lock.xkb"
        source = Path(__file__).resolve().parents[2] / "libs/keymap/src/us-de.xkb"
        # A compiled keymap need not assign a symbol to the Escape position.
        lines = source.read_text().splitlines(keepends=True)
        keymap.write_text("".join(line for line in lines if "key <ESC>" not in line))
        helper = FAKE_HELPER.replace('b"secret"', 'b"z"')
        env = lock_env(directory)
        executable(directory / "chkpwd", helper)
        config = f"keyboard-layouts = us,de\nkeyboard-keymap = {keymap}\n"

        with session(env=env, config=config) as s:
            client = s.client(CLIENT, "keyboard-layout")
            s.send("Super+Shift+Space")
            line(client.stderr, rb"^layout indicator 1 de$")
            lock = lock_client(s)
            wait_drawn(lock)
            s.send("y", "Return")
            assert lock.wait(timeout=1) == 0
            s.finish()


def session_lock_crash():
    with scratch() as directory, session(env=lock_env(directory)) as s:
        s.client(CLIENT)
        lock = lock_client(s)
        wait_drawn(lock)
        lock.send_signal(signal.SIGKILL)
        lock.wait()

        # The lock client died: the session stays locked and shows a solid fallback.
        frame = s.frame()
        first = frame.pixel(5, 5)

        assert max(first) < 40
        assert all(frame.pixel(x, y) == first for x, y in CORNERS + ((160, 120),))

        # A new lock client takes over and unlocks with the right password.
        again = lock_client(s)
        wait_drawn(again)
        s.send("s", "e", "c", "r", "e", "t", "Return")
        assert again.wait() == 0
        s.pixels(*((x, y, CLIENT) for x, y in CORNERS))
        s.finish()

    for mode in ("proto-lock-duplicate", "proto-lock-role"):
        with session() as s:
            client = s.client(CLIENT)
            invalid = s.process([HELPER, mode])
            assert invalid.wait() == 0
            frame = s.frame()
            first = frame.pixel(5, 5)
            assert max(first) < 40
            assert all(frame.pixel(x, y) == first for x, y in CORNERS + ((160, 120),))
            assert client.poll() is None
