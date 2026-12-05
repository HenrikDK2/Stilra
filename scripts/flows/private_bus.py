"""Private D-Bus daemons for headless flows."""

import os
import subprocess
from contextlib import contextmanager
from xml.sax.saxutils import escape

from flow_session import line
from session_io import phase


@contextmanager
def private_bus(directory, address=None, *, config=None, policy=None, env=None, stderr=None):
    """Yield the daemon's address after readiness and reap it on exit.

    With no config the daemon uses the dev shell's session config when available.
    A policy string supplies the contents of the default policy in a private config.
    """
    address = address or f"unix:path={directory / 'bus'}"

    if policy is not None:
        config = directory / "bus.conf"
        config.write_text(
            f"<busconfig><type>session</type><listen>{escape(address)}</listen>"
            "<auth>EXTERNAL</auth>"
            f'<policy context="default">{policy}</policy></busconfig>'
        )

    if config is None:
        config = (os.environ if env is None else env).get("DBUS_TEST_SESSION_CONFIG")

    mode = f"--config-file={config}" if config else "--session"

    with phase("bus_startup"):
        daemon = subprocess.Popen(
            ["dbus-daemon", mode, "--nofork", "--print-address=1", f"--address={address}"],
            stdout=subprocess.PIPE,
            stderr=stderr,
            env=env,
            start_new_session=True,
        )

    with daemon:
        try:
            with phase("bus_startup"):
                ready = line(daemon.stdout, b"^unix:")

            yield ready.strip().decode()
        finally:
            with phase("teardown"):
                daemon.kill()
                daemon.wait()
