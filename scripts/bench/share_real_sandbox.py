"""Fully private screen sharing stack for `scripts/bench/share-real`.

One sandbox = private XDG_RUNTIME_DIR, dbus-daemon, pipewire, wireplumber
(policy profile: no ALSA, Bluetooth or camera monitors), headless wm with its
wm-portal, and the stock xdg-desktop-portal frontend configured through
wm-portals.conf. Nothing reads the caller's runtime dir, buses or PipeWire:
the environment is rebuilt from a whitelist and checked before every spawn.
"""

import ctypes
import os
import select
import shutil
import signal
import struct
import subprocess as sp
import tempfile
from contextlib import ExitStack
from pathlib import Path

from flow_session import line
from share_real_portal import DESKTOP, Bus

REPO = Path(__file__).resolve().parents[2]
PORTAL_DATA = REPO / "packages/wm/wm-portal/data"
BACKEND = "org.freedesktop.impl.portal.desktop.wm"
SOCKET = "wm-real"
TIMEOUT = 10

# Variables copied from the caller; everything else is dropped or set below.
KEEP = (
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "TERM",
    "LD_LIBRARY_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "PYTHONPATH",
)

# Must never reach a sandbox process: they would point at the live session.
FORBIDDEN = ("PIPEWIRE_REMOTE", "PULSE_SERVER", "WAYLAND_SOCKET", "DISPLAY")

# Paths (or bus addresses) that must resolve inside the sandbox.
PRIVATE = (
    "XDG_RUNTIME_DIR",
    "PIPEWIRE_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "XDG_DESKTOP_PORTAL_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "DBUS_SYSTEM_BUS_ADDRESS",
)

BUS_CONFIG = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={root}/bus</listen>
  <servicedir>{root}/services</servicedir>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"""


class Created:
    """Watch `directory` for `name` to appear (IN_CREATE) without polling."""

    def __init__(self, directory, name):
        self.directory = directory
        self.name = os.fsencode(name)

    def __enter__(self):
        self.libc = ctypes.CDLL(None, use_errno=True)
        self.fd = self.libc.inotify_init1(os.O_CLOEXEC)

        if (
            self.fd < 0
            or self.libc.inotify_add_watch(self.fd, os.fsencode(self.directory), 0x100) < 0
        ):
            raise OSError(ctypes.get_errno(), "inotify")

        return self

    def __exit__(self, *exc):
        os.close(self.fd)

    def wait(self, timeout):
        while True:
            ready, _, _ = select.select([self.fd], [], [], timeout)
            assert ready, f"{self.name.decode()} not created in {self.directory}"
            batch = os.read(self.fd, 4096)
            offset = 0

            while offset < len(batch):
                _, _, _, length = struct.unpack_from("iIII", batch, offset)
                offset += 16

                if batch[offset : offset + length].rstrip(b"\0") == self.name:
                    return

                offset += length


def store_share(program, name):
    """`share/<name>` of the Nix package providing `program` on PATH."""
    path = shutil.which(program)
    assert path, f"{program} not on PATH: run inside `nix develop`"

    return Path(path).resolve().parents[1] / "share" / name


def bus_path(address):
    assert address.startswith("unix:path="), address

    return address.removeprefix("unix:path=").split(",")[0]


class Sandbox:
    """Start with `with Sandbox(bin_dir, size, pick) as sandbox:`; every process dies on exit."""

    def __init__(self, bin_dir, size, pick, config=None):
        self.bin = Path(bin_dir)
        self.size = size
        self.pick = pick
        # wm config text, written to $XDG_CONFIG_HOME/stilra/config before wm starts.
        self.config = config
        self.stack = ExitStack()

    def __enter__(self):
        try:
            self.root = Path(
                self.stack.enter_context(tempfile.TemporaryDirectory(prefix="wm-share-real-"))
            )
            self.env = self.environment()
            self.layout()
            self.start_bus()
            self.start_pipewire()
            self.spawn("wireplumber", ["wireplumber", "--profile", "policy"])
            self.start_wm()
            self.start_frontend()
        except BaseException:
            self.stack.close()
            raise

        return self

    def __exit__(self, *exc):
        self.stack.close()

    def environment(self):
        root = self.root
        env = {key: os.environ[key] for key in KEEP if key in os.environ}
        env.update(
            XDG_RUNTIME_DIR=str(root / "run"),
            PIPEWIRE_RUNTIME_DIR=str(root / "run"),
            XDG_CONFIG_HOME=str(root / "config"),
            XDG_STATE_HOME=str(root / "state"),
            XDG_DATA_HOME=str(root / "data"),
            XDG_CACHE_HOME=str(root / "cache"),
            XDG_CONFIG_DIRS=str(root / "config-dirs"),
            XDG_DATA_DIRS=str(root / "data-dirs"),
            XDG_DESKTOP_PORTAL_DIR=str(root / "portals"),
            DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/bus",
            # No system bus in the sandbox: rtkit, logind and BlueZ lookups fail closed.
            DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={root}/no-system-bus",
            # Stock configs from the dev shell's store paths, never /etc.
            PIPEWIRE_CONFIG_DIR=str(store_share("pipewire", "pipewire")),
            WIREPLUMBER_CONFIG_DIR=str(store_share("wireplumber", "wireplumber")),
            XDG_CURRENT_DESKTOP="wm",
            XDG_SESSION_TYPE="wayland",
            WAYLAND_DISPLAY=SOCKET,
            WM_TEST_PORTAL_PICK=self.pick,
        )

        # `SHARE_REAL_PW_DEBUG=4 just share-real`: verbose libpipewire logs in every process.
        if "SHARE_REAL_PW_DEBUG" in os.environ:
            env["PIPEWIRE_DEBUG"] = os.environ["SHARE_REAL_PW_DEBUG"]

        return env

    def check(self, env):
        """Refuse to spawn unless every session path points into this sandbox."""
        root = str(self.root.resolve())
        live = os.environ.get("XDG_RUNTIME_DIR")

        for key in FORBIDDEN:
            assert key not in env, f"{key} would leak into the sandbox"

        for key in PRIVATE + ("NOTIFY_SOCKET",):
            value = env.get(key)

            if value is None and key == "NOTIFY_SOCKET":
                continue

            path = bus_path(value) if key.startswith("DBUS_") else value
            resolved = os.path.realpath(path)
            assert resolved == root or resolved.startswith(root + "/"), (
                f"{key}={value} outside {root}"
            )
            assert not live or not resolved.startswith(os.path.realpath(live)), (
                f"{key} in live runtime dir"
            )

    def layout(self):
        root = self.root

        for name in (
            "run",
            "config",
            "state",
            "data",
            "cache",
            "config-dirs",
            "data-dirs",
            "portals",
            "services",
            "logs",
        ):
            (root / name).mkdir(mode=0o700)

        (root / "bus.conf").write_text(BUS_CONFIG.format(root=root))

        if self.config is not None:
            (root / "config/stilra").mkdir()
            (root / "config/stilra/config").write_text(self.config)

        # With XDG_DESKTOP_PORTAL_DIR set the frontend reads its config from there too.
        shutil.copy(PORTAL_DATA / "wm.portal", root / "portals")
        shutil.copy(PORTAL_DATA / "wm-portals.conf", root / "portals")

        # The frontend activates the permission store on demand.
        store = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-permission-store"
        (root / "services/org.freedesktop.impl.portal.PermissionStore.service").write_text(
            f"[D-BUS Service]\nName=org.freedesktop.impl.portal.PermissionStore\nExec={store}\n"
        )

    def spawn(self, name, args, env=None, **kw):
        """Start `args` in its own process group with output in logs/<name>.log."""
        environment = dict(self.env, **(env or {}))
        self.check(environment)
        kw.setdefault("stdout", open(self.root / f"logs/{name}.log", "wb"))
        kw.setdefault("stderr", sp.STDOUT)
        process = sp.Popen(args, env=environment, start_new_session=True, **kw)

        def stop():
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

            process.wait()

        self.stack.callback(stop)

        return process

    def start_bus(self):
        bus = self.spawn(
            "dbus",
            ["dbus-daemon", "--nofork", "--print-address", f"--config-file={self.root}/bus.conf"],
            stdout=sp.PIPE,
        )
        address = bus.stdout.readline().decode().strip()
        assert bus_path(address) == f"{self.root}/bus", address
        self.bus = Bus(self.env["DBUS_SESSION_BUS_ADDRESS"])
        self.stack.callback(self.bus.close)

    def start_pipewire(self):
        """Block until pipewire creates its socket (inotify; it has no readiness signal)."""
        with Created(self.root / "run", "pipewire-0") as created:
            self.spawn("pipewire", ["pipewire"])
            created.wait(TIMEOUT)

    def start_wm(self):
        """Headless wm spawns the sibling wm-portal, which claims the backend name."""
        self.wm = self.spawn(
            "wm",
            [
                self.bin / "wm",
                "--backend",
                "headless",
                "--socket",
                SOCKET,
                "--size",
                self.size,
                "--dump",
                self.root / "frame",
            ],
            stdout=sp.PIPE,
            stderr=open(self.root / "logs/wm.log", "wb"),
        )
        assert self.wm.stdout.readline() == f"{SOCKET}\n".encode()
        self.wm_fd = os.pidfd_open(self.wm.pid)
        self.stack.callback(os.close, self.wm_fd)
        self.bus.wait_owner(BACKEND)

    def start_frontend(self):
        frontend = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-desktop-portal"
        self.spawn("xdg-desktop-portal", [frontend, "--verbose"])
        self.bus.wait_owner(DESKTOP)

    def portal_pid(self):
        """Pid of the wm-portal process wm spawned."""
        for entry in Path("/proc").iterdir():
            if not entry.name.isdigit():
                continue

            try:
                stat = (entry / "stat").read_text()
            except OSError:
                continue

            name = stat[stat.index("(") + 1 : stat.rindex(")")]
            parent = int(stat[stat.rindex(")") + 2 :].split()[1])

            if name == "wm-portal" and parent == self.wm.pid:
                return int(entry.name)

        raise AssertionError("wm-portal not running")

    def client(self, *args):
        """A flow-client surface; returns once it has entered the output."""
        process = self.spawn(
            "client", [self.bin / "examples/flow-client", *args], stderr=sp.PIPE, stdout=sp.DEVNULL
        )
        line(process.stderr, b"entered")

        return process

    def save_logs(self, directory):
        """Copy every daemon log out of the sandbox before it is deleted."""
        shutil.rmtree(directory, ignore_errors=True)
        shutil.copytree(self.root / "logs", directory)
        print(f"logs: {directory}")

    def log_tails(self):
        for log in sorted((self.root / "logs").glob("*.log")):
            lines = log.read_text(errors="replace").splitlines()[-15:]
            print(f"--- {log.name}\n" + "\n".join(lines))
