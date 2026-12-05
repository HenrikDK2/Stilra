"""Stilra login through private greeter IPC, evdev and the software compositor."""

import json
import os
import shlex
import socket
import struct
import subprocess
from contextlib import contextmanager
from pathlib import Path

from jeepney import HeaderFields, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from flow_session import BIN, line, scratch, session
from greeter_frames import (
    blurred,
    caps_hint,
    danger,
    focused,
    frame_matching,
    metrics,
    reference,
    submit_arrow,
    text_area,
)
from input_devices import EV_KEY, Fake
from picker_flow import bus
from session_io import recorded_frames

ENTER, TAB, RIGHT, DOWN, ESCAPE, CAPS = 28, 15, 106, 108, 1, 58
SECRET = (31, 18, 46, 19, 18, 20)
SUCCESS = {"type": "success"}
PROMPT = {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password:"}


@contextmanager
def greeter(
    *,
    system_bus=None,
    wallpaper=False,
    users="alice bob",
    state=None,
    pointer=False,
    motion=None,
    scanout_fault=False,
):
    with scratch() as directory, socket.socket(socket.AF_UNIX) as server:
        server.settimeout(2)
        address = directory / "greetd"
        server.bind(str(address))
        server.listen(1)
        keyboard = directory / "keyboard"
        os.mkfifo(keyboard)
        mouse = directory / "mouse"
        frames = directory / "frames"
        frames.mkdir()
        entries = directory / "wayland-sessions"
        entries.mkdir()
        (entries / "stilra.desktop").write_text(
            '[Desktop Entry]\nName=Stilra\nExec=sh -c "printf signed-in"\nDesktopNames=wm\n'
        )
        (entries / "!greeter-test.desktop").write_text(
            '[Desktop Entry]\nName=! Test session\nExec=/other "two words" "\'quoted"\n'
            "DesktopNames=Other;Test;\n"
        )
        env = {
            "GREETD_SOCK": str(address),
            "STILRA_GREETER_USERS": users,
            "XDG_DATA_DIRS": str(directory),
            "WM_TEST_EVDEV": f"keyboard:greeter:{keyboard}",
            "WM_TEST_ANIMATION_FRAMES": str(frames),
            "DBUS_SYSTEM_BUS_ADDRESS": system_bus or f"unix:path={directory}/unused-bus",
        }

        if pointer:
            os.mkfifo(mouse)
            env["WM_TEST_EVDEV"] += f",mouse:greeter-mouse:{mouse}"

        if state is not None:
            env["XDG_STATE_HOME"] = str(state)

        settings = ""

        if motion is not None:
            env["WM_TEST_ANIMATIONS"] = None
            settings += f"animations {{\n enabled = {motion}\n speed = 3\n}}\n"

        if wallpaper:
            picture = directory / "wallpaper.ppm"
            pixels = bytes((40, 100, 220)) * 128 + bytes((90, 35, 155)) * 128
            picture.write_bytes(b"P6\n16 16\n255\n" + pixels)
            settings += f"wallpaper {{\n path = {picture}\n}}\n"

        if settings:
            default = directory / "default.conf"
            default.write_text(settings)
            env["STILRA_DEFAULT_CONFIG"] = str(default)

        stream = recorded_frames(frames)
        args = (
            "--size",
            "5120x1440" if scanout_fault else os.getenv("STILRA_GREETER_SIZE", "800x600"),
            "--greeter",
            BIN / "stilra-greeter",
        )
        config = "panel = on\nkeybinds {\n Mod+Return = exit\n}\n"

        wm = BIN / "wm"

        if scanout_fault:
            # Model a scanout destination that the kernel cannot pin. Disable
            # the optional NOWAIT fast path to exercise the guarded row copy.
            wrapper = directory / "wm"
            wrapper.write_text(
                "#!/bin/sh\nexec strace -D -qq -o /dev/null "
                "-e trace=preadv2,process_vm_writev -e inject=preadv2:error=EOPNOTSUPP "
                f'-e inject=process_vm_writev:error=EFAULT {shlex.quote(str(wm))} "$@"\n'
            )
            wrapper.chmod(0o700)
            wm = wrapper

        try:
            with session(*args, env=env, config=config, wm=wm) as s:
                fake = Fake(keyboard)
                cursor = Fake(mouse) if pointer else None

                try:
                    line(s.wm.stdout, rb"^drawn$")
                    assert not (s.path / "wm-test").exists()
                    initial = frame_matching(
                        stream,
                        lambda frame: (
                            (not users or focused(frame, answer=True))
                            and (not wallpaper or blurred(frame))
                        ),
                    )

                    assert not submit_arrow(initial)

                    if wallpaper:
                        reference("STILRA_GREETER_SCREENSHOT", initial)

                    yield s, fake, server, stream, cursor
                finally:
                    if cursor is not None:
                        cursor.close()

                    fake.close()
        finally:
            stream.close()


def keys(fake, *codes):
    fake.send(1000, *(event for code in codes for event in ((EV_KEY, code, 1), (EV_KEY, code, 0))))


def reply(peer, data):
    payload = json.dumps(data).encode()
    peer.sendall(struct.pack("=I", len(payload)) + payload)


def request(stream, kind, **fields):
    size = struct.unpack("=I", stream.read(4))[0]
    message = json.loads(stream.read(size))
    assert message == {"type": kind, **fields}

    return message


def prompt(peer, frames, message=PROMPT, previous=None):
    reply(peer, message)

    needs_answer = message["auth_message_type"] in ("visible", "secret")

    if message["auth_message_type"] == "error":
        return frame_matching(frames, danger)

    requires_note = message != PROMPT

    return frame_matching(
        frames,
        lambda frame: (
            focused(frame, answer=needs_answer)
            and (not requires_note or max(text_area(frame)) > 110)
            and text_area(frame) != previous
        ),
    )


def scanout_shm():
    with greeter(scanout_fault=True) as (_, fake, server, _, _):
        keys(fake, *SECRET, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="alice")


def success():
    with greeter(wallpaper=True) as (s, fake, server, frames, _):
        keys(fake, 30, ESCAPE, CAPS)
        frame_matching(frames, caps_hint)
        keys(fake, CAPS, *SECRET)
        frame_matching(frames, submit_arrow)
        keys(fake, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="alice")
            reply(peer, PROMPT)
            request(stream, "post_auth_message_response", response="secret")
            reply(peer, SUCCESS)
            start = request(
                stream,
                "start_session",
                cmd=["'sh'", "'-c'", "'printf signed-in'"],
                env=["XDG_SESSION_TYPE=wayland", "XDG_CURRENT_DESKTOP=wm"],
            )
            reply(peer, SUCCESS)
            assert s.wm.wait(timeout=2) == 0
            command = " ".join(start["cmd"])
            assert subprocess.check_output(["sh", "-c", command], timeout=2) == b"signed-in"


def wrong():
    with greeter() as (s, fake, server, frames, _):
        keys(fake, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="alice")
            # Hold the reply until the pending frame drains any earlier focus
            # frames. The initial field and the password prompt look alike.
            frame_matching(frames, lambda frame: not focused(frame, answer=True))
            prompt(peer, frames)
            keys(fake, 30, ENTER)
            request(stream, "post_auth_message_response", response="a")
            reply(
                peer,
                {
                    "type": "error",
                    "error_type": "auth_error",
                    "description": "Wrong password",
                },
            )
            request(stream, "cancel_session")
            reply(peer, SUCCESS)
            error = frame_matching(frames, danger)
            center, field = metrics(error)
            red, green, _ = error.pixel(center, field)
            assert red > green + 35
            reference("STILRA_GREETER_ERROR_SCREENSHOT", error)
            assert s.wm.poll() is None

            # Retry on the same connection after the failed transaction is cancelled.
            keys(fake, ENTER)
            request(stream, "create_session", username="alice")


def conversation():
    with greeter() as (s, fake, server, frames, _):
        keys(fake, RIGHT, TAB, TAB, TAB, ENTER, DOWN, ENTER, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="bob")
            previous = None

            for kind, text, answer, codes in (
                ("info", "Welcome", None, ()),
                ("error", "A token is required", None, ()),
                ("visible", "Recovery code:", "1", (2,)),
                ("secret", "New password:", "secret", SECRET),
            ):
                current = prompt(
                    peer,
                    frames,
                    {"type": "auth_message", "auth_message_type": kind, "auth_message": text},
                    previous,
                )
                previous = text_area(current)
                keys(fake, *codes, ENTER)
                request(stream, "post_auth_message_response", response=answer)

            reply(peer, SUCCESS)
            request(
                stream,
                "start_session",
                cmd=["'/other'", "'two words'", "''\\''quoted'"],
                env=["XDG_SESSION_TYPE=wayland", "XDG_CURRENT_DESKTOP=Other:Test"],
            )
            reply(peer, SUCCESS)
            assert s.wm.wait(timeout=2) == 0


def timers(pid):
    for path in Path(f"/proc/{pid}/fdinfo").iterdir():
        try:
            lines = path.read_text().splitlines()
        except FileNotFoundError:
            continue

        fields = dict(line.split(":", 1) for line in lines if ":" in line)

        if "clockid" in fields:
            yield fields["it_value"].strip(), fields["it_interval"].strip()


def sleep_button(frame):
    unit = min(frame.height, 1800)
    side = unit * 40 // 1000
    margin = unit * 20 // 1000
    right = frame.width - margin - 2 * (side + unit * 7 // 1000)
    bottom = frame.height - margin

    return max(frame.crop(right - side, bottom - side, side, side).data) > 160


def power_idle():
    with bus() as address, open_dbus_connection(address) as logind:
        claimed = logind.send_and_get_reply(message_bus.RequestName("org.freedesktop.login1", 4))
        assert claimed.body == (1,)

        with greeter(system_bus=address) as (s, fake, _, frames, _):
            message = logind.receive(timeout=2)
            assert message.header.fields[HeaderFields.member] == "CanSuspend"
            logind.send(new_method_return(message, signature="s", body=("yes",)))

            frame_matching(frames, sleep_button)
            children = Path(f"/proc/{s.wm.pid}/task/{s.wm.pid}/children")
            (child,) = map(int, children.read_text().split())

            # No periodic timer on either process. Only the clock's next-minute
            # one-shot is armed in the client.
            assert all(value == "(0, 0)" for value, _ in timers(s.wm.pid))
            (clock,) = [(value, interval) for value, interval in timers(child) if value != "(0, 0)"]
            assert clock[1] == "(0, 0)"

            for tabs, method in ((4, "Reboot"), (5, "PowerOff"), (6, "Suspend")):
                keys(fake, *([TAB] * tabs), ENTER)
                message = logind.receive(timeout=2)
                assert message.header.fields[HeaderFields.member] == method
                assert message.body == (False,)
                frame_matching(frames, lambda frame: max(text_area(frame)) > 110)
                logind.send(new_method_return(message))
                frame_matching(frames, lambda frame: focused(frame, answer=True))


FLOWS = {
    "greeter-scanout-shm": scanout_shm,
    "greeter-success": success,
    "greeter-wrong-password": wrong,
    "greeter-conversation": conversation,
    "greeter-power-idle": power_idle,
}
