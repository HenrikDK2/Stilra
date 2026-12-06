"""Discover the active compositor and manage one capture per display."""

import fcntl
from datetime import UTC, datetime
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
from pathlib import Path
import socket
import struct
import tempfile


class Session:
    """Use the Wayland display to scope IPC and the collector lease."""

    def __init__(self, env=None):
        env = os.environ if env is None else env
        self.display = env.get("WAYLAND_DISPLAY")
        runtime = env.get("XDG_RUNTIME_DIR")

        if not self.display or not runtime:
            raise ValueError("WAYLAND_DISPLAY and XDG_RUNTIME_DIR must identify a Stilra session")

        self.runtime = Path(runtime)
        display = self.runtime / self.display
        self.profile = display.with_name(display.name + ".profile")
        key = hashlib.sha256(os.fsencode(display)).hexdigest()[:12]
        self.control = self.runtime / f"profile-{key}.sock"
        self.lock = self.runtime / f"profile-{key}.lock"

    def capture_path(self, prefix=""):
        state = os.environ.get("XDG_STATE_HOME")
        root = Path(state) if state and Path(state).is_absolute() else Path.home() / ".local/state"
        profiles = root / "stilra/profiles"
        profiles.mkdir(mode=0o700, parents=True, exist_ok=True)
        stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")

        return Path(tempfile.mkdtemp(prefix=f"{prefix}{stamp}-", dir=profiles))

    def acquire(self, stack):
        lock = stack.enter_context(self.lock.open("a"))

        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ValueError("a profile is already active for this display") from error

        self.control.unlink(missing_ok=True)

    def components(self):
        prefix = self.profile.name + "."
        return {
            int(suffix): entry
            for entry in self.profile.parent.glob(prefix + "*")
            if (suffix := entry.name.removeprefix(prefix)).isdecimal() and entry.is_socket()
        }

    def request(self, command, endpoint=None):
        return self.exchange(command, endpoint)[0]

    def sample_memory(self):
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as channel:
            channel.setblocking(False)

            try:
                channel.sendto(b"memory", str(self.profile))
            except (BlockingIOError, FileNotFoundError, ConnectionRefusedError):
                pass

    def exchange(self, command, endpoint=None):
        credential_size = struct.calcsize("3i")

        with tempfile.TemporaryDirectory(prefix="pf", dir=self.runtime) as directory:
            with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as channel:
                channel.bind(str(Path(directory) / "s"))
                channel.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
                channel.settimeout(15)
                channel.connect(str(endpoint or self.profile))
                channel.send(os.fsencode(command))
                reply, ancillary, _, _ = channel.recvmsg(8192, socket.CMSG_SPACE(credential_size))

        message = os.fsdecode(reply)

        if message != "ok" and not message.startswith("ok "):
            raise ValueError(f"compositor profile {command.split()[0]}: {message}")

        for level, kind, packet in ancillary:
            if level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS:
                pid, uid, _ = struct.unpack("3i", packet)

                if uid == os.getuid() and pid > 0:
                    return pid, message.removeprefix("ok").removeprefix(" ")

        raise ValueError("profile response lacks compositor credentials")

    def finish_components(self, endpoints, directory):
        def finish(item):
            pid, endpoint = item

            try:
                self.request("sync", endpoint)
            except (OSError, ValueError) as error:
                return pid, str(error)

            if not any(directory.glob(f"*-{pid}.trace.json")):
                return pid, "component returned no trace file"

            return None

        with ThreadPoolExecutor(max_workers=8) as pool:
            return dict(sorted(error for error in pool.map(finish, endpoints.items()) if error))

    def command(self, command):
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as channel:
            try:
                channel.connect(str(self.control))
            except (FileNotFoundError, ConnectionRefusedError):
                return None

            channel.sendall(command.encode())
            channel.shutdown(socket.SHUT_WR)

            with channel.makefile(encoding="utf-8") as response:
                return response.read().strip()
