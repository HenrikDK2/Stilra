"""Measure settled idle windows in private headless benchmark sessions."""

from contextlib import closing
import os
import subprocess as sp
import time
from unittest.mock import patch

from jeepney import HeaderFields, MessageType, message_bus, new_method_return

import bench_session as bench
from bench_deadline import scenario_deadline
from bench_xwayland import XWaylandRun
from desktop_core import events

LOGIN = "org.freedesktop.login1"
AUTHORITY = "org.freedesktop.PolicyKit1"
NETWORK_MANAGER = "org.freedesktop.NetworkManager"
IDLE_SETTLE_SECONDS = 0.1
IDLE_SECONDS = 2
STARTUP_SAMPLES = 4


def cold_start(_count):
    """Time fresh compositor processes through their first headless frame."""
    samples = []

    for _ in range(STARTUP_SAMPLES):
        with bench.session(trace=True) as session:
            trace = events(session)
            first = next(stamp for stamp, name, _ in trace if name == "frame")
            samples.append(first - session.started_ns)

    return {"Cold first frame": samples}


def idle(_count, seconds=IDLE_SECONDS, *, x11=False, desktop=False):
    """Measure a settled, mapped client with no input or updates."""
    with bench.session(wallpaper=not desktop) as session:
        with scenario_deadline(20, label="idle desktop startup"):
            companions = idle_companions(session) if desktop else {}

        if x11:
            XWaylandRun(session, 0, {}).x_client()
        else:
            client = session.process([session.bench, "surface", "ready-keys"], stdout=sp.PIPE)
            bench.receive(client, "shown")

        # The first callback can reach the client before startup has drained.
        session.mark("idle-gap")
        time.sleep(IDLE_SETTLE_SECONDS)
        window = bench.resource_observer.get()
        window(session.wm.pid, "start")

        for name, process in companions.items():
            window(process.pid, "start", name)

        session.mark("measured")
        time.sleep(seconds)

        for name, process in companions.items():
            window(process.pid, "end", name)

        session.finish()

    return {"Xwayland idle" if x11 else "Idle": []}


def xwayland_idle(count):
    return idle(count, seconds=1, x11=True)


def short_idle(count):
    return idle(count, seconds=1)


def desktop_idle(count):
    with patch.dict(os.environ, {"WM_BENCH_IDLE_STAGES": "1"}):
        return idle(count, desktop=True)


def reply(connection, member, signature="", body=()):
    while True:
        message = connection.receive(timeout=bench.TIMEOUT)

        if (
            message.header.message_type == MessageType.method_call
            and message.header.fields.get(HeaderFields.member) == member
        ):
            connection.send(new_method_return(message, signature, body))
            return


def start_agents(session, env, connection):
    for name in (LOGIN, AUTHORITY, NETWORK_MANAGER):
        response = connection.send_and_get_reply(message_bus.RequestName(name, 4))

        if response.body != (1,):
            raise RuntimeError(f"could not own idle fixture bus name {name}")

    binary = session.bench.with_name("stilra-polkit")
    polkit = session.process([binary, "--watch-parent"], env=env, stdin=sp.PIPE)
    reply(connection, "GetSessionByPID", "o", ("/session",))
    reply(connection, "Get", "v", (("s", "bench"),))
    reply(connection, "RegisterAuthenticationAgent")
    network = session.process([binary, "--watch-parent", "--network"], env=env, stdin=sp.PIPE)
    reply(connection, "RegisterWithCapabilities")

    return polkit, network


def start_launcher(session, env):
    # The headless fixture has no user systemd instance to import state into.
    commands = session.path / "session-commands"
    commands.mkdir()

    for name in ("dbus-update-activation-environment", "systemctl"):
        command = commands / name
        command.write_text("#!/bin/sh\nexit 0\n")
        command.chmod(0o700)

    env = dict(
        env,
        PATH=f"{commands}:{env['PATH']}",
        STILRA_SESSION_BACKEND="headless",
        STILRA_HEADLESS_RENDERER=env.get("WM_BENCH_RENDERER", "software"),
        STILRA_HEADLESS_SIZE=bench.SIZE,
    )
    launcher = session.process([session.bench.with_name("stilra-session")], env=env, stdout=sp.PIPE)
    bench.receive(launcher, f"wayland-stilra-{launcher.pid}")

    return launcher


def idle_companions(session):
    from private_bus import private_bus
    from share_real_portal import Bus

    wallpaper = session.start_wallpaper()
    session.wait_layer(wallpaper)
    address = session.stack.enter_context(private_bus(session.path, env=session.env))
    env = dict(
        session.env,
        DBUS_SESSION_BUS_ADDRESS=address,
        DBUS_SYSTEM_BUS_ADDRESS=address,
        STILRA_SESSION="1",
    )
    bus = session.stack.enter_context(closing(Bus(address)))
    portal = session.process([session.bench.with_name("wm-portal")], env=env)
    bus.wait_owner("org.freedesktop.impl.portal.desktop.wm")
    panel = session.process(
        [session.bench.with_name("panel")],
        env=dict(env, WAYLAND_DEBUG="client"),
        stderr=sp.PIPE,
    )
    session.wait_layer(panel)
    # Keep panel's logind queries separate from the registration exchange.
    agent_path = session.path / "agent-bus"
    agent_path.mkdir()
    agent_address = session.stack.enter_context(private_bus(agent_path, env=env))
    agent_bus = session.stack.enter_context(closing(Bus(agent_address)))
    agent_env = dict(env, DBUS_SYSTEM_BUS_ADDRESS=agent_address)
    polkit, network = start_agents(session, agent_env, agent_bus.connection)
    launcher = start_launcher(session, env)
    osd = session.process([session.bench.with_name("osd"), "caps", "on"], env=env)

    if osd.wait(timeout=bench.TIMEOUT):
        raise RuntimeError("OSD failed to exit after its overlay")

    return {
        "wallpaper": wallpaper,
        "panel": panel,
        "wm-portal": portal,
        "polkit": polkit,
        "network-agent": network,
        "stilra-session": launcher,
    }
