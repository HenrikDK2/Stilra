"""Drive the Devices sidebar against a private UDisks2 fixture."""

import os
import re
import subprocess
from contextlib import contextmanager, ExitStack
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import CONFIG, files_session
from flow_session import BIN, line
from panel_fixture import Pointer
from private_bus import private_bus

BUS_POLICY = '<allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/>'


def files_devices():
    with TemporaryDirectory(prefix="files-devices-") as directory:
        directory = Path(directory)
        main = directory / "mounted"
        other = directory / "other"
        report = directory / "terminal"
        script = directory / "report-cwd"
        main.mkdir()
        other.mkdir()
        os.mkfifo(report)
        script.write_text(f'#!/bin/sh\npwd > "{report}"\n')
        script.chmod(0o700)

        with (
            private_bus(directory, policy=BUS_POLICY) as address,
            devices_fixture(address, main, other) as fixture,
        ):
            exercise(address, fixture, main, script, report)


@contextmanager
def devices_fixture(address, mounted, other):
    with subprocess.Popen(
        [BIN / "examples/files-devices-fixture", mounted],
        stdout=subprocess.PIPE,
        cwd=other,
        env={**os.environ, "DBUS_SESSION_BUS_ADDRESS": address},
    ) as fixture:
        try:
            line(fixture.stdout, b"^ready")
            yield fixture
        finally:
            if fixture.poll() is None:
                fixture.kill()


def files_devices_bus_restart():
    with TemporaryDirectory(prefix="files-devices-bus-") as directory, ExitStack() as initial:
        directory = Path(directory)
        mounted = directory / "mounted"
        mounted.mkdir()
        address = f"unix:path={directory / 'bus'}"
        initial.enter_context(private_bus(directory, address, policy=BUS_POLICY))
        initial.enter_context(devices_fixture(address, mounted, directory))

        with files_session(app_env={"DBUS_SYSTEM_BUS_ADDRESS": address}) as (_, app, _, _):
            line(app.stderr, rb"files-devices rows=\d+ managed=1")
            initial.close()
            line(app.stderr, rb"files-devices rows=\d+ managed=0")

            with (
                private_bus(directory, address, policy=BUS_POLICY),
                devices_fixture(address, mounted, directory),
            ):
                line(app.stderr, rb"files-devices rows=\d+ managed=1")


def exercise(address, fixture, main, script, report):
    with files_session(
        config=CONFIG + f"files {{\n    terminal = {script}\n}}\n",
        app_env={"DBUS_SYSTEM_BUS_ADDRESS": address},
    ) as (display, app, _, _):
        state = line(app.stderr, rb"files-devices rows=(?:[2-9]|\d{2,}) managed=1")
        rows = int(re.search(rb"rows=(\d+)", state)[1])
        client = Pointer(display)
        # Header, padding, Places heading, Home, Bookmarks heading, Devices heading.
        top = 52 + 8 + 4 * 32 + (rows - 1) * 50
        client.click((100, top + 16))
        line(fixture.stdout, b"^mounted")
        listed = rb"files-listed .*" + re.escape(os.fsencode(main))
        barrier = line(app.stderr, listed + rb"|files-device-property .*Drive\.Ata")
        assert re.search(listed, barrier), barrier

        client.click((228, top + 16))
        line(fixture.stdout, b"^busy")
        line(app.stderr, rb"files-device-error Busy: files-devices")
        client.click((100, top + 83))

        with report.open() as stream:
            assert stream.readline().strip() == str(main.with_name("other"))

        client.click((204, top + 16))
        line(fixture.stdout, b"^unmounted 0")
        line(fixture.stdout, b"^unmounted 1")
        line(app.stderr, rb"files-device-complete")

        client.click((100, top + 16))
        line(fixture.stdout, b"^mounted")
        line(app.stderr, rb"files-listed .*" + re.escape(os.fsencode(main)))
        client.click((228, top + 16))
        line(fixture.stdout, b"^unmounted 0")
        line(fixture.stdout, b"^unmounted 1")
        line(fixture.stdout, b"^powered off")
        line(app.stderr, rb"files-devices rows=\d+ managed=0")


def named_flows():
    return {
        "files-devices": files_devices,
        "files-devices-bus-restart": files_devices_bus_restart,
    }
