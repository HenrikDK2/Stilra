"""Time a real desktop start after a private greetd conversation."""

from contextlib import ExitStack, closing
import os
from pathlib import Path
from queue import Queue
import subprocess as sp
import sys
import tempfile
from threading import Thread

from jeepney import HeaderFields, MessageType, new_error, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from bench_deadline import scenario_deadline
from bench_paths import SCRIPTS
from bench_startup import STAMP, cache_samples, first_surface
import bench_session as bench
from session_io import log_lines
from share_real_portal import Bus

sys.path.append(str(SCRIPTS / "journey"))
from greeter_cases import child, login
from panel_cases import NOTIFICATIONS, notify
from session_env import environment
from sharing import prepare, start_audio_video, start_buses, start_frontend


LOGIN = "org.freedesktop.login1"
AUTHORITY = "org.freedesktop.PolicyKit1"
NETWORK = "org.freedesktop.NetworkManager"


def services(connection, ready):
    """Reply on the private bus and timestamp real companion service calls."""
    with closing(connection):
        while True:
            try:
                message = connection.receive()
            except (EOFError, OSError):
                return

            if message.header.message_type != MessageType.method_call:
                continue

            member = message.header.fields[HeaderFields.member]
            stamp = bench.CLOCK()

            if member == "GetSessionByPID":
                pid = message.body[0]
                try:
                    command = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
                except FileNotFoundError:
                    command = [b""]

                if Path(os.fsdecode(command[0])).name == "lock" and b"--watch" in command:
                    ready.put(("lock watcher session lookup", stamp))

                reply = new_method_return(message, "o", ("/session",))
            elif member == "Get" and message.body == (LOGIN + ".Session", "Id"):
                reply = new_method_return(message, "v", (("s", "startup"),))
            elif member == "RegisterAuthenticationAgent":
                reply = new_method_return(message)
                ready.put(("polkit registration", stamp))
            elif member == "Register" and message.body == ("org.stilra.NetworkAgent",):
                reply = new_method_return(message)
                ready.put(("NM agent registration", stamp))
            elif member == "UnregisterAuthenticationAgent":
                reply = new_method_return(message)
            elif member == "GetAll":
                reply = new_method_return(message, "a{sv}", ({},))
            else:
                reply = new_error(message, "org.freedesktop.DBus.Error.UnknownMethod")

            try:
                connection.send(reply)
            except OSError:
                return


def service_name(address, name, stage, ready):
    with closing(Bus(address)) as bus:
        bus.wait_owner(name)
        ready.put((stage, bench.CLOCK()))


def desktop_sample(cache):
    with (
        tempfile.TemporaryDirectory(prefix="wm-start-") as directory,
        ExitStack() as stack,
        scenario_deadline(20, label="desktop startup"),
    ):
        root = Path(directory)
        binary = Path(os.environ["WM_BENCH_EXE"]).resolve()
        renderer = os.environ["WM_BENCH_RENDERER"]
        env = environment(root, binary.parent, renderer, scale="1")
        env.update(STILRA_HEADLESS_SIZE=bench.SIZE, WM_TEST_SHARE_DIRECT="allow")

        if cache is not None:
            env["XDG_CACHE_HOME"] = str(cache)

        config = root / "config/stilra/config"
        image = bench.wallpaper_image(binary, root, bench.SIZE).resolve()
        config.write_text(config.read_text().replace(str(root / "wallpapers"), str(image)))
        logs = root / "state/stilra/logs"
        logs.mkdir(parents=True)
        prepare(root, env)

        peers = []
        stamps = {}

        def observe(name):
            stamps[name] = bench.CLOCK()

        def wait_for_peers():
            for peer in peers:
                peer.join(timeout=10)

        stack.callback(wait_for_peers)
        observe("private buses exec")
        start_buses(stack, root, env)
        observe("private buses ready")
        dbus = open_dbus_connection(env["DBUS_SYSTEM_BUS_ADDRESS"])

        for name in (LOGIN, AUTHORITY, NETWORK):
            assert dbus.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        ready = Queue()
        peers.append(Thread(target=services, args=(dbus, ready)))

        for name, stage in (
            ("org.freedesktop.impl.portal.desktop.wm", "portal backend name ready"),
            (NOTIFICATIONS, "notifications name ready"),
        ):
            args = (env["DBUS_SESSION_BUS_ADDRESS"], name, stage, ready)
            peers.append(Thread(target=service_name, args=args))

        for peer in peers:
            peer.start()

        start_audio_video(stack, env, child, observe=observe)

        session = login(root, stack, env, renderer, size=bench.SIZE, observe=observe)
        env["WAYLAND_DISPLAY"] = session.stdout.readline().decode().strip()

        if env["WAYLAND_DISPLAY"] != f"wayland-stilra-{session.pid}":
            raise RuntimeError(f"session socket absent: {env['WAYLAND_DISPLAY']}")

        observe("wm socket ready")
        bench.resource_observer.get()(session.pid, "start")
        stamps["wm exec"] = next(
            int(STAMP.search(row)[1])
            for row in log_lines(logs / "stilra-session.log", stack)
            if row.endswith(b"msg=starting compositor\n")
        )

        for app in ("panel", "wallpaper"):
            role = f'namespace="{app}"'.encode()
            stages = first_surface(logs / "wm.log", stack, role, stamps["wm exec"])

            for stage, stamp in zip(("connect", "commit", "map"), stages, strict=True):
                stamps[f"{app} {stage}"] = stamp

        sp.run(["grim", "-g", "0,0 1x1", "-"], env=env, stdout=sp.DEVNULL, check=True)
        observe("usable desktop frame")

        while not all(stage in stamps for stage in SERVICE_STAGES):
            stage, stamp = ready.get(timeout=5)
            stamps.setdefault(stage, stamp)

        observe("portal frontend exec")
        start_frontend(stack, env, child)
        observe("portal frontend name ready")

        with closing(open_dbus_connection(env["DBUS_SESSION_BUS_ADDRESS"])) as notifications:
            observe("notification Notify")
            assert notify(notifications) > 0
            _, _, stamps["notification toast map"] = first_surface(
                logs / "wm.log", stack, rb'namespace="notifications"', stamps["notification Notify"]
            )

        sp.run(["grim", "-g", "0,0 1x1", "-"], env=env, stdout=sp.DEVNULL, check=True)
        observe("notification toast frame")
        bench.resource_observer.get()(session.pid, "end")
        return tuple(stamps[end] - stamps[start] for start, end in DESKTOP_STAGES)


SERVICE_STAGES = (
    "portal backend name ready",
    "notifications name ready",
    "polkit registration",
    "NM agent registration",
    "lock watcher session lookup",
)
DESKTOP_STAGES = (
    ("private buses exec", "private buses ready"),
    ("PipeWire exec", "PipeWire socket ready"),
    ("PipeWire socket ready", "WirePlumber spawned"),
    ("greeter exec", "greeter frame"),
    ("greeter frame", "greetd start_session reply"),
    ("greetd start_session reply", "session exec"),
    *(
        ("session exec", stage)
        for stage in (
            "wm exec",
            "wm socket ready",
            "panel connect",
            "panel commit",
            "panel map",
            "wallpaper connect",
            "wallpaper commit",
            "wallpaper map",
            "usable desktop frame",
            *SERVICE_STAGES,
        )
    ),
    ("greeter exec", "usable desktop frame"),
    ("portal frontend exec", "portal frontend name ready"),
    ("notification Notify", "notification toast map"),
    ("notification Notify", "notification toast frame"),
)


def desktop_startup(count):
    results = {}
    stages = tuple(f"{start} to {end}" for start, end in DESKTOP_STAGES)
    cache_samples(results, "desktop timeline", stages, desktop_sample, count)
    return results
