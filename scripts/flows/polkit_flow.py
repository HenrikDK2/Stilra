"""Exercise the agent with a private authority, real layer input and an unprivileged helper."""

import os
import pwd
import subprocess
from contextlib import closing

from jeepney import DBusAddress, HeaderFields, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from flow_session import BIN, line, scratch, session
from greeter_flow import frame_matching, keys, reference
from input_devices import Fake
from picker_flow import FONT_CONFIG, bus
from session_io import recorded_frames

SERVICE = "org.freedesktop.PolicyKit1"
AGENT = SERVICE + ".AuthenticationAgent"
PATH = "/org/stilra/PolicyKit1/AuthenticationAgent"
SECRET = (31, 18, 46, 19, 18, 20)


def method(peer, member):
    while True:
        msg = peer.receive(timeout=3)

        if msg.header.fields.get(HeaderFields.member) == member:
            return msg


def begin(peer, agent, cookie, identity=False):
    users = [("unix-user", {"uid": ("u", 0)})]

    if identity:
        uid = next(entry.pw_uid for entry in pwd.getpwall() if entry.pw_uid)
        users.append(("unix-user", {"uid": ("u", uid)}))

    msg = new_method_call(
        agent,
        "BeginAuthentication",
        "sssa{ss}sa(sa{sv})",
        (
            "org.stilra.install",
            "Authentication is required to install software",
            "",
            {},
            cookie,
            users,
        ),
    )
    serial = next(peer.outgoing_serial)
    peer.send(msg, serial=serial)

    return serial


def run(case):
    with bus() as address, open_dbus_connection(address) as peer, scratch() as directory:
        for name in (SERVICE, "org.freedesktop.login1"):
            assert peer.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        keyboard = directory / "keyboard"
        os.mkfifo(keyboard)
        frames = directory / "frames"
        frames.mkdir()
        env = {
            "DBUS_SYSTEM_BUS_ADDRESS": address,
            "STILRA_POLKIT_HELPER": str(BIN / "examples/fixture-helper"),
            "STILRA_TEST_POLKIT_EVENTS": "1",
            "WM_TEST_EVDEV": f"keyboard:polkit:{keyboard}",
            "WM_TEST_ANIMATION_FRAMES": str(frames),
        }

        if case == "legacy":
            env["STILRA_POLKIT_COOKIE_MODE"] = "argv"

        size = os.getenv("STILRA_POLKIT_SIZE", "640x480") if case == "success" else "640x480"

        with (
            closing(recorded_frames(frames)) as stream,
            session("--size", size, env=env, config=FONT_CONFIG) as wm,
            closing(Fake(keyboard)) as fake,
        ):
            proc = wm.process(
                [BIN / "stilra-polkit"], stdout=subprocess.PIPE, stderr=subprocess.PIPE
            )
            query = method(peer, "GetSessionByPID")
            assert query.body == (proc.pid,)
            peer.send(new_method_return(query, "o", ("/test/session",)))
            query = method(peer, "Get")
            peer.send(new_method_return(query, "v", (("s", "test-session"),)))
            registration = method(peer, "RegisterAuthenticationAgent")
            subject, locale, path = registration.body
            assert subject == ("unix-session", {"session-id": ("s", "test-session")})
            assert locale and path == PATH
            agent = DBusAddress(PATH, registration.header.fields[HeaderFields.sender], AGENT)
            peer.send(new_method_return(registration))
            first = begin(peer, agent, case, case == "identity")
            line(proc.stdout, b"^prompt$")
            initial = frame_matching(
                stream,
                lambda frame: (
                    max(frame.crop(frame.width // 2 - 180, frame.height // 2 + 8, 12, 12).data) > 85
                ),
            )

            if case == "success":
                reference("STILRA_POLKIT_SCREENSHOT", initial)

            keys(fake, 28)

            if case == "queue":
                second = begin(peer, agent, "queued")

            if case == "identity":
                keys(fake, 15, 15, 15, 28, 108, 28)
                line(proc.stdout, b"^prompt$")

            if case in ("retry", "failure"):
                for attempt in range(3 if case == "failure" else 1):
                    keys(fake, 17, 28)
                    line(proc.stdout, b"^cleared$")

                    if attempt < 2:
                        line(proc.stdout, b"^prompt$")

            if case == "cancel":
                keys(fake, 31, 1)
            elif case == "authority-cancel":
                peer.send(new_method_call(agent, "CancelAuthentication", "s", (case,)))
            elif case != "failure":
                keys(fake, *SECRET, 28)
                line(proc.stdout, b"^cleared$")

                if case == "otp":
                    line(proc.stdout, b"^prompt$")
                    keys(fake, 24, 20, 25, 28)

            line(proc.stdout, b"^cleared$")
            result = response(peer, first)
            error = result.header.fields.get(HeaderFields.error_name)

            if case in ("cancel", "authority-cancel"):
                assert error == SERVICE + ".Error.Cancelled"
            elif case == "failure":
                assert error == SERVICE + ".Error.Failed"
            else:
                assert error is None

            if case == "queue":
                line(proc.stdout, b"^prompt$")
                peer.send(new_method_call(agent, "CancelAuthentication", "s", ("queued",)))
                assert (
                    response(peer, second)
                    .header.fields[HeaderFields.error_name]
                    .endswith(".Cancelled")
                )

            proc.terminate()
            unregister = method(peer, "UnregisterAuthenticationAgent")
            assert unregister.body == (subject, PATH)
            peer.send(new_method_return(unregister))
            assert proc.wait(timeout=3) == 0
            wm.finish()
            logs = proc.stderr.read() + wm.wm.stderr.read() + (wm.path / "trace").read_bytes()
            assert b"secret" not in logs


def response(peer, serial):
    while True:
        reply = peer.receive(timeout=3)

        if reply.header.fields.get(HeaderFields.reply_serial) == serial:
            return reply


FLOWS = {
    "polkit-" + case: (lambda case=case: run(case))
    for case in (
        "success",
        "legacy",
        "retry",
        "failure",
        "otp",
        "cancel",
        "authority-cancel",
        "identity",
        "queue",
    )
}
