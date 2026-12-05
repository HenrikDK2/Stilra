"""Stilra login through private greeter IPC, evdev and the software compositor."""

import json
import os
import socket
import struct
import subprocess
from contextlib import contextmanager
from pathlib import Path

from jeepney import HeaderFields, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from flow_session import BIN, line, scratch, session
from frame_pixels import Frame
from input_devices import EV_KEY, Fake
from picker_flow import bus
from session_io import recorded_frames

ENTER, TAB, LEFT_SHIFT, RIGHT = 28, 15, 42, 106
SECRET = (31, 18, 46, 19, 18, 20)
SUCCESS = {"type": "success"}
PROMPT = {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password:"}
NOTE = (220, 348, 360, 54)
ANSWER_FOCUS = (217, 423)
SUBMIT_FOCUS = (217, 474)


@contextmanager
def greeter(*, system_bus=None):
    with scratch() as directory, socket.socket(socket.AF_UNIX) as server:
        server.settimeout(2)
        address = directory / "greetd"
        server.bind(str(address))
        server.listen(1)
        keyboard = directory / "keyboard"
        os.mkfifo(keyboard)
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
            "STILRA_GREETER_USERS": "alice bob",
            "XDG_DATA_DIRS": str(directory),
            "WM_TEST_EVDEV": f"keyboard:greeter:{keyboard}",
            "WM_TEST_ANIMATION_FRAMES": str(frames),
            "DBUS_SYSTEM_BUS_ADDRESS": system_bus or f"unix:path={directory}/unused-bus",
        }
        stream = recorded_frames(frames)
        args = ("--size", "800x600", "--greeter", BIN / "stilra-greeter")
        config = "panel = on\nkeybinds {\n Mod+Return = exit\n}\n"

        try:
            with session(*args, env=env, config=config) as s:
                fake = Fake(keyboard)

                try:
                    line(s.wm.stdout, rb"^drawn$")
                    assert not (s.path / "wm-test").exists()
                    frame_matching(stream, lambda frame: focused(frame, SUBMIT_FOCUS))
                    yield s, fake, server, stream
                finally:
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


def frame_matching(frames, predicate):
    for raw in frames:
        frame = Frame.parse(raw)

        if predicate(frame):
            return frame


def text_area(frame):
    return frame.crop(*NOTE).data


def danger(frame):
    pixels = text_area(frame)

    return any(red > 145 and red > green + 35 for red, green in zip(pixels[::3], pixels[1::3]))


def focused(frame, point):
    return max(frame.pixel(*point)) > 80


def prompt(peer, frames, message=PROMPT, previous=None):
    reply(peer, message)

    # Disabled choices are drawn during IO. The answer focus or acknowledgment
    # focus is drawn only once the next authentication message can be answered.
    needs_answer = message["auth_message_type"] in ("visible", "secret")
    control = ANSWER_FOCUS if needs_answer else SUBMIT_FOCUS

    return frame_matching(
        frames, lambda frame: focused(frame, control) and text_area(frame) != previous
    )


def success():
    with greeter() as (s, fake, server, frames):
        keys(fake, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="alice")
            shot = prompt(peer, frames)
            screenshot = os.getenv("STILRA_GREETER_SCREENSHOT")

            if screenshot:
                Path(screenshot).write_bytes(
                    f"P6\n{shot.width} {shot.height}\n255\n".encode() + shot.data
                )

            keys(fake, *SECRET, ENTER)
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
    with greeter() as (s, fake, server, frames):
        keys(fake, ENTER)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request(stream, "create_session", username="alice")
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
            assert text_area(error).count(0) < len(text_area(error))
            assert s.wm.poll() is None

            # Retry on the same connection after the failed transaction is cancelled.
            keys(fake, ENTER)
            request(stream, "create_session", username="alice")


def conversation():
    with greeter() as (s, fake, server, frames):
        fake.send(
            1000,
            (EV_KEY, LEFT_SHIFT, 1),
            (EV_KEY, TAB, 1),
            (EV_KEY, TAB, 0),
            (EV_KEY, TAB, 1),
            (EV_KEY, TAB, 0),
            (EV_KEY, LEFT_SHIFT, 0),
        )
        keys(fake, RIGHT, TAB, RIGHT, TAB, ENTER)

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


def power_idle():
    with bus() as address, open_dbus_connection(address) as logind:
        claimed = logind.send_and_get_reply(message_bus.RequestName("org.freedesktop.login1", 4))
        assert claimed.body == (1,)

        with greeter(system_bus=address) as (s, fake, _, frames):
            children = Path(f"/proc/{s.wm.pid}/task/{s.wm.pid}/children")
            (child,) = map(int, children.read_text().split())

            # No periodic timer on either process. Only the clock's next-minute
            # one-shot is armed in the client.
            assert all(value == "(0, 0)" for value, _ in timers(s.wm.pid))
            (clock,) = [(value, interval) for value, interval in timers(child) if value != "(0, 0)"]
            assert clock[1] == "(0, 0)"

            keys(fake, TAB, ENTER)
            message = logind.receive(timeout=2)
            assert message.header.fields[HeaderFields.member] == "Reboot"
            assert message.body == (False,)
            logind.send(new_method_return(message))
            frame_matching(frames, lambda frame: focused(frame, SUBMIT_FOCUS))

            keys(fake, TAB, TAB, ENTER)
            message = logind.receive(timeout=2)
            assert message.header.fields[HeaderFields.member] == "PowerOff"
            assert message.body == (False,)
            logind.send(new_method_return(message))


FLOWS = {
    "greeter-success": success,
    "greeter-wrong-password": wrong,
    "greeter-conversation": conversation,
    "greeter-power-idle": power_idle,
}
