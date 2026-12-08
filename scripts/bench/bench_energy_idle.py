"""Rank idle desktop processes by scheduler runtime and voluntary switches."""

from contextlib import closing
from pathlib import Path
import os
import socket
import subprocess as sp
import time

from bench_deadline import scenario_deadline
from bench_energy import wait_until
from bench_idle import start_agents
import bench_session as bench
from bench_xwayland import XWaylandRun
from desktop_wallpaper import write_slides
from directory_events import CREATE, DirectoryEvents
from session_io import log_lines
from share_real_portal import Bus
from share_real_sandbox import BUS_CONFIG

SETTLE_SECONDS = 0.25
IDLE_SECONDS = 2


def process_id(parent, comm):
    for pid in bench.descendants(parent):
        try:
            if Path(f"/proc/{pid}/comm").read_text().strip() == comm:
                return pid
        except FileNotFoundError:
            continue

    raise RuntimeError(f"{comm} is not running under pid {parent}")


def idle_window(processes, seconds=IDLE_SECONDS):
    observe = bench.resource_observer.get()
    wait_until(time.monotonic() + SETTLE_SECONDS)

    for name, pid in processes.items():
        observe(pid, "start", name)

    wait_until(time.monotonic() + seconds)

    for name, pid in processes.items():
        observe(pid, "end", name)


def services(session):
    config = session.path / "bus.conf"
    config.write_text(BUS_CONFIG.format(root=session.path))
    address = f"unix:path={session.path}/bus"
    env = session.env | {
        "DBUS_SESSION_BUS_ADDRESS": address,
        "DBUS_SYSTEM_BUS_ADDRESS": address,
        "PIPEWIRE_RUNTIME_DIR": str(session.path),
        "STILRA_SESSION": "1",
        "XDG_CURRENT_DESKTOP": "wm",
        "XDG_SESSION_TYPE": "wayland",
    }
    (session.path / "services").mkdir()
    daemon = session.process(
        ["dbus-daemon", f"--config-file={config}", "--nofork", "--print-address=1"],
        env=env,
        stdout=sp.PIPE,
    )

    if not bench.receive(daemon).startswith(address + ","):
        raise RuntimeError("private D-Bus daemon returned a foreign address")

    bus = Bus(address)
    session.stack.callback(bus.close)

    with DirectoryEvents(session.path, CREATE) as events:
        pipewire = session.process(["pipewire"], env=env)
        assert b"pipewire-0" in events.names(timeout=bench.TIMEOUT)

    wireplumber = session.process(["wireplumber", "--profile", "policy"], env=env)
    portal = session.process([session.bench.with_name("wm-portal")], env=env)
    bus.wait_owner("org.freedesktop.impl.portal.desktop.wm")
    polkit, network = start_agents(session, env, bus.connection)
    peers = {"polkit": polkit.pid, "network-agent": network.pid}
    peers.update(
        {
            "D-Bus": daemon.pid,
            "PipeWire": pipewire.pid,
            "WirePlumber": wireplumber.pid,
            "portal": portal.pid,
        }
    )

    return env, bus, peers


def desktop(session, env, bus):
    path = Path(env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"
    before = path.read_bytes().count(b"\n")
    log = closing(log_lines(path, session.stack))
    XWaylandRun(session, 0, {}).x_client()
    panel = session.process([session.bench.with_name("panel")], env=env)
    notify = session.process([session.bench.with_name("stilra-notify")], env=env)
    bus.wait_owner("org.freedesktop.Notifications")
    wallpaper = session.start_wallpaper()
    session.wait_layer(wallpaper)
    folder = session.path / "idle-files"
    folder.mkdir()
    files = session.process([session.bench.with_name("files"), folder], env=env)
    session.send("Print")
    osd = session.process([session.bench.with_name("osd"), "power"], env=env)
    pending = (b'app_id=Some("files")', b'namespace="screenshot"', b'namespace="osd')

    with log as rows:
        for index, row in enumerate(rows):
            if index >= before and b"msg=first map" in row:
                pending = tuple(match for match in pending if match not in row)

                if not pending:
                    break

    return {
        "panel": panel.pid,
        "notifications": notify.pid,
        "Files": files.pid,
        "wallpaper": wallpaper.pid,
        "wm (desktop)": session.wm.pid,
        "OSD": osd.pid,
        "Xwayland": process_id(session.wm.pid, "Xwayland"),
        "screenshot": process_id(session.wm.pid, "screenshot"),
    }


def greeter(session):
    endpoint = session.path / "greetd"
    listener = session.stack.enter_context(socket.socket(socket.AF_UNIX))
    listener.bind(str(endpoint))
    listener.listen()
    server = session.process(
        [
            session.bench.with_name("wm"),
            "--backend",
            "headless",
            "--socket",
            "bench-greeter",
            "--size",
            bench.SIZE,
            "--renderer",
            os.environ["WM_BENCH_RENDERER"],
            "--greeter",
            session.bench.with_name("stilra-greeter"),
        ],
        env=session.env | {"GREETD_SOCK": str(endpoint)},
        stdout=sp.PIPE,
    )
    bench.receive(server, "drawn")

    return process_id(server.pid, "stilra-greeter")


def idle_desktop(_count):
    with scenario_deadline(30, label="component idle"), bench.session(wallpaper=False) as session:
        env, bus, processes = services(session)
        processes.update(desktop(session, env, bus))
        processes["greeter"] = greeter(session)
        idle_window(processes)
        lock = session.process([session.bench.with_name("lock")], stdout=sp.PIPE)
        bench.receive(lock, "drawn")
        idle_window({"lock": lock.pid})

    return {}


def idle_slideshow(_count):
    with scenario_deadline(20, label="slideshow idle"), bench.session(wallpaper=False) as session:
        slides = session.path / "slides"
        write_slides(session, slides)
        wallpaper = session.process(
            [
                session.bench.with_name("wallpaper"),
                "-i",
                slides,
                "--order",
                "sorted",
                "--interval",
                "3s",
                "--transition",
                "fade",
                "--duration",
                "0ms",
            ],
            env=session.env | {"WAYLAND_DEBUG": "client"},
            stderr=sp.PIPE,
        )
        session.wait_layer(wallpaper)
        idle_window({"slideshow": wallpaper.pid}, seconds=3.5)
        session.finish()

    return {}
