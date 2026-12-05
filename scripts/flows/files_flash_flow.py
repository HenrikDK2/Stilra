"""Flash disk images through a private UDisks2 broker and regular files."""

import lzma
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import files_session
from files_devices_flow import BUS_POLICY
from flow_session import BIN, line
from panel_fixture import Pointer
from private_bus import private_bus

MIB = 1024 * 1024
PAYLOAD = bytes(range(256)) * 4096


def command(fixture, text):
    fixture.stdin.write(text + b"\n")
    fixture.stdin.flush()


def run(mode):
    with TemporaryDirectory(prefix="files-flash-") as directory:
        directory = Path(directory)
        target = directory / "target"
        size = 128 * MIB if mode in ("cancel", "unplug") else MIB

        with target.open("wb") as file:
            file.truncate(size)

        with (
            private_bus(directory, policy=BUS_POLICY) as address,
            subprocess.Popen(
                [BIN / "examples/files-flash-fixture", target, mode],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                env={**os.environ, "DBUS_SESSION_BUS_ADDRESS": address},
            ) as fixture,
        ):
            try:
                line(fixture.stdout, b"^ready")
                exercise(address, fixture, target, size, mode)
            finally:
                fixture.kill()


def exercise(address, fixture, target, size, mode):
    def prepare(home):
        if mode == "xz":
            (home / "boot.img.xz").write_bytes(lzma.compress(PAYLOAD))
            return

        with (home / "boot.img").open("wb") as image:
            image.write(PAYLOAD)
            image.truncate(size)

    with files_session(prepare=prepare, app_env={"DBUS_SYSTEM_BUS_ADDRESS": address}) as (
        display,
        app,
        _home,
        _,
    ):
        line(app.stderr, b"files-ready")
        pointer = Pointer(display)
        pointer.run("move 300 103", "button right down")
        line(app.stderr, b"files-menu-ready")
        pointer.run("button right up")
        display.send("End", "Return")
        ready = {b"files-flash-targets count=1", b"files-flash-image bytes="}

        while ready:
            event = line(app.stderr, b"|".join(ready))
            ready = {mark for mark in ready if mark not in event}

        # The small drive is shown. The USB drive mounted at /home is excluded.
        display.send("Down", "Tab", "Return")
        line(app.stderr, b"files-flash-disabled")
        command(fixture, b"add")
        line(app.stderr, b"files-flash-targets count=2$")
        display.send("Down", "Return")
        line(app.stderr, b"files-flash-confirm")
        display.send("Tab", "Return")
        line(fixture.stdout, b"^unmounted")
        line(fixture.stdout, b"^opened")

        if mode == "cancel":
            line(app.stderr, rb"files-flash-progress verify=false bytes=[1-9]")
            display.send("Escape")
            line(app.stderr, b"files-flash-result Cancelled")
        elif mode == "unplug":
            line(app.stderr, rb"files-flash-progress verify=false bytes=[1-9]")
            command(fixture, b"unplug")
            line(app.stderr, b"files-flash-result Failed: Target drive was unplugged")
        elif mode == "mismatch":
            line(app.stderr, b"files-flash-result Failed: Verification mismatch")
        else:
            line(app.stderr, rb"files-flash-progress verify=true bytes=[1-9]")
            line(app.stderr, b"files-flash-result Done")
            assert target.read_bytes() == PAYLOAD
            display.send("Tab", "Return")
            line(app.stderr, b"files-flash-ejected")


def named_flows():
    return {
        "files-flash": lambda: run("success"),
        "files-flash-mismatch": lambda: run("mismatch"),
        "files-flash-cancel": lambda: run("cancel"),
        "files-flash-unplug": lambda: run("unplug"),
        "files-flash-xz": lambda: run("xz"),
    }
