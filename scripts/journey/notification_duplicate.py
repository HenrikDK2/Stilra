"""A second stilra-notify stands down without disturbing the session's daemon."""

import subprocess
from contextlib import closing

from jeepney.io.blocking import open_dbus_connection

from jeepney import DBusAddress, new_method_call
from notification_cases import HISTORY, NAME, notify, snapshot
from sharing import Bus


def duplicate(desktop):
    """A second stilra-notify exits cleanly and leaves the session's daemon serving."""
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        before = notify(bus, "Before duplicate", "first daemon")

        second = subprocess.Popen(
            ["stilra-notify"],
            env=desktop.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

        try:
            output, errors = second.communicate(timeout=20)
        except subprocess.TimeoutExpired:
            second.kill()
            raise AssertionError("duplicate stilra-notify kept running") from None

        assert second.returncode == 0, f"duplicate stilra-notify exited {second.returncode}"
        assert "address in use" not in errors + output, errors
        assert "stilra-notify already running" in errors + output, errors
        assert notify(bus, "After duplicate", "same daemon") > before
        assert snapshot(bus)[1].keys() >= {before}
        public = DBusAddress(HISTORY.object_path, NAME, HISTORY.interface)
        denied = bus.send_and_get_reply(new_method_call(public, "Snapshot"))
        assert denied.header.message_type.name == "error", "history served on the public name"
