"""Check the real terminal's lifetime after its launcher stops."""

import os
import select
import signal
import time
from contextlib import contextmanager
from pathlib import Path

from visuals import deadline, first_map


@contextmanager
def launched_foot(desktop, app_id, trigger):
    started = time.monotonic_ns()
    trigger()

    with deadline(f"{app_id} did not map"):
        first_map(desktop, rb'app_id=Some\("' + app_id.encode() + rb'"\)', started)

    for path in Path("/proc").glob("[0-9]*/cmdline"):
        try:
            argv = path.read_bytes().split(b"\0")
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue

        if argv[1:3] == [b"-a", app_id.encode()]:
            pid = int(path.parent.name)
            break
    else:
        raise AssertionError(f"No foot process for {app_id}")

    fd = os.pidfd_open(pid)

    try:
        session = os.getsid(pid)
        yield fd
        assert not select.select([fd], [], [], 0)[0], "Foot died with its launcher"
        desktop.region((960, 540, 16, 16), lambda shot: shot.pixel(0, 0) != (34, 96, 142))
        desktop.key("Alt+F4")
        assert select.select([fd], [], [], 5)[0], "Foot did not close normally"
        assert session != pid, "Foot remained the direct launcher's session leader"
    finally:
        if not select.select([fd], [], [], 0)[0]:
            signal.pidfd_send_signal(fd, signal.SIGTERM)
            assert select.select([fd], [], [], 5)[0], "Foot did not exit after SIGTERM"

        os.close(fd)


def install_run_app(home):
    launches = home / "04-Launch"
    launches.mkdir()
    script = launches / "Run foot"
    script.write_text("#!/bin/sh\nexec foot -a files-launch-survivor\n")
    script.chmod(0o700)


def keep_run_app(desktop, open_folder, listed, process):
    desktop.step("run foot from Files and close Files")
    folder = desktop.home / "04-Launch"
    open_folder(desktop, folder, listed, row=4)

    with launched_foot(desktop, "files-launch-survivor", lambda: desktop.key("Home", "Return")):
        desktop.key("Super+Shift+2", "Ctrl+w")
        assert process.wait(timeout=5) == 0
        desktop.key("Super+2")

    desktop.key("Super+1")
