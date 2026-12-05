"""Login tests use a private bus, pipe-backed device leases and the fake KMS clock."""

import os
import pwd
import shutil
import signal
import subprocess as sp
from pathlib import Path

from jeepney import DBusAddress, HeaderFields, new_method_return, new_signal
from jeepney.bus_messages import message_bus
from jeepney.fds import FileDescriptor
from jeepney.io.blocking import open_dbus_connection

from flow_session import BIN, line, scratch
from picker_flow import bus

SESSION = DBusAddress("/test/session", interface="org.freedesktop.login1.Session")


def live_session(outcome="exit"):
    with (
        scratch() as root,
        bus() as address,
        open_dbus_connection(address, enable_fds=True) as peer,
    ):
        assert peer.send_and_get_reply(
            message_bus.RequestName("org.freedesktop.login1", 4)
        ).body == (1,)
        env = dict(
            os.environ,
            XDG_RUNTIME_DIR=str(root),
            XDG_CONFIG_HOME=str(root),
            XDG_STATE_HOME=str(root),
            DBUS_SYSTEM_BUS_ADDRESS=address,
            DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/bus",
            WM_TEST_COMPANIONS="off",
            WM_TEST_IDLE="off",
            WM_PORTAL="",
            WM_TEST_KMS_SEAT="1",
            WM_TEST_KMS_NODES=str(root),
            WM_TEST_TIME_SCALE="50" if outcome == "watchdog" else "1",
        )

        if outcome == "watchdog":
            (root / "hold-flip").touch()

        args = [
            BIN / "wm",
            "--backend",
            "headless",
            "--socket",
            "wm-test",
            "--size",
            "320x240",
            "--kms-fake",
            "clock",
            "--planes",
            "default",
            "--renderer",
            "software",
            "--xwayland",
            "off",
        ]

        def call(member):
            message = peer.receive(timeout=3)
            assert message.header.fields.get(HeaderFields.member) == member, message

            return message

        wm = sp.Popen(args, env=env, stdout=sp.PIPE, stderr=sp.PIPE)

        try:
            peer.send(new_method_return(call("GetSessionByPID"), "o", (SESSION.object_path,)))
            peer.send(new_method_return(call("Get"), "v", (("(so)", ("seat-test", "/test/seat")),)))
            control = call("TakeControl")
            assert control.body == (False,)
            peer.send(new_method_return(control))
            device = call("TakeDevice")
            assert device.body == (0, 0)
            read_fd, write_fd = os.pipe()

            with os.fdopen(read_fd, "rb") as lease, FileDescriptor(write_fd) as fd:
                peer.send(new_method_return(device, "hb", (fd, False)))
                fd.close()
                line(wm.stdout, b"wm-test")

                if outcome == "watchdog":
                    line(wm.stderr, b"startup watchdog: no output presented")
                    assert wm.wait(timeout=2) != 0
                else:
                    line(wm.stderr, b"fake seat presented")
                    kind = "gone" if outcome == "error" else "pause"
                    peer.send(new_signal(SESSION, "PauseDevice", "uus", (0, 0, kind)))

                    if outcome == "error":
                        line(wm.stderr, b"display device removed")
                        assert wm.wait(timeout=2) != 0
                    else:
                        ack = call("PauseDeviceComplete")
                        assert lease.read() == b""
                        resume_output(peer, wm, ack)

                assert lease.read() == b""
        finally:
            if wm.poll() is None:
                wm.kill()

            wm.wait()


def resume_output(peer, wm, ack):
    read_fd, write_fd = os.pipe()

    with os.fdopen(read_fd, "rb") as lease, FileDescriptor(write_fd) as fd:
        # Send resume before the reply so wm must dispatch the signal buffered by the call.
        peer.send(new_signal(SESSION, "ResumeDevice", "uuh", (0, 0, fd)))
        peer.send(new_method_return(ack))
        fd.close()
        line(wm.stderr, b"fake KMS resumed")
        line(wm.stderr, b"fake seat presented")
        wm.terminate()
        assert wm.wait(timeout=2) == 0
        assert lease.read() == b""


def session_wrapper():
    with scratch() as root:
        shutil.copy(BIN / "stilra-session", root)
        account = pwd.getpwuid(os.getuid())

        for name, script in {
            "dbus-update-activation-environment": (
                'echo "dbus $*"; if [ "$1" = --systemd ]; then\n'
                'printf "profile %s %s\\n" "$SHELL" "$XDG_RUNTIME_DIR"; fi'
            ),
            "systemctl": 'echo "systemctl $*"',
            "wm": """printf "profile %s %s\\n" "$SHELL" "$XDG_RUNTIME_DIR"
echo "$XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP $WAYLAND_DISPLAY $*"
case "$OUTCOME" in
    exit) exit 0 ;;
    crash) kill -KILL "$$" ;;
    *) trap 'exit 0' TERM; echo ready; read -r unused ;;
esac""",
        }.items():
            path = root / name
            path.write_text("#!/bin/sh\n" + script + "\n")
            path.chmod(0o755)

        env = dict(
            os.environ,
            PATH=f"{root}:{os.environ['PATH']}",
            XDG_RUNTIME_DIR=str(root),
            LOGNAME=account.pw_name,
            SHELL="/wrong-shell",
        )
        env.pop("STILRA_LOG_DIR", None)
        profile = f"profile {account.pw_shell} {root}\n".encode()

        for outcome, stop, status in (
            ("exit", None, 0),
            ("crash", None, 137),
            ("term", signal.SIGTERM, 0),
            ("hup", signal.SIGHUP, 0),
        ):
            check_session_exit(
                root,
                dict(env, OUTCOME=outcome, XDG_STATE_HOME=str(root / outcome)),
                profile,
                stop,
                status,
            )


def check_session_exit(root, env, profile, stop, status):
    with sp.Popen(
        [root / "stilra-session"],
        env=env,
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        stderr=sp.PIPE,
        bufsize=0,
    ) as session:
        try:
            imported = line(session.stdout, b"^dbus ").decode().split()
            assert line(session.stdout, b"^profile ") == profile
            assert line(session.stdout, b"^profile ") == profile
            started = line(session.stdout, b"^wayland ").decode().split()

            if stop is not None:
                line(session.stdout, b"^ready$")
                session.send_signal(stop)

            assert session.wait(timeout=2) == status
            output, stderr = session.communicate(timeout=2)
            cleanup = output.decode().splitlines()
        finally:
            if session.poll() is None:
                session.kill()

        log = (Path(env["XDG_STATE_HOME"]) / "stilra/logs/stilra-session.log").read_bytes()
        assert b"component=stilra-session" in log and log in stderr
        assert imported[:2] == ["dbus", "--systemd"]
        assert {
            "WAYLAND_DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
            "XDG_SESSION_DESKTOP",
            "XDG_RUNTIME_DIR",
            "SHELL",
            "PATH",
        }.issubset(imported[2:])
        session_type, desktop, display, *args = started
        assert (session_type, desktop) == ("wayland", "wm")
        assert args == ["--backend", "kms", "--socket", display]
        assert cleanup == [
            "systemctl --user stop graphical-session.target",
            "dbus " + " ".join(f"{name}=" for name in imported[2:]),
            "systemctl --user unset-environment " + " ".join(imported[2:]),
        ]
