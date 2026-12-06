"""Screen sharing through the private desktop portal and PipeWire."""

import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from directory_events import CREATE, DirectoryEvents

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS / "bench"))
from share_real_portal import DESKTOP, Bus, Cast


def prepare(root, env):
    config = root / "config/xdg-desktop-portal"
    config.mkdir()
    portals = root / "data/xdg-desktop-portal/portals"
    portals.mkdir(parents=True)
    source = SCRIPTS.parent / "packages/wm/wm-portal/data"
    shutil.copy(source / "wm.portal", portals)
    shutil.copy(source / "wm-portals.conf", config)
    (root / "data/applications/org.stilra.Journey.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=Desktop Journey\nExec=python3\n"
    )

    services = root / "services"
    services.mkdir()
    permission_store = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-permission-store"
    name = "org.freedesktop.impl.portal.PermissionStore"
    (services / (name + ".service")).write_text(
        f"[D-BUS Service]\nName={name}\nExec={permission_store}\n"
    )
    env.update(
        XDG_DESKTOP_PORTAL_DIR=str(portals),
        PIPEWIRE_RUNTIME_DIR=str(root),
        XDG_CURRENT_DESKTOP="wm",
        XDG_SESSION_TYPE="wayland",
    )


def start_audio_video(stack, env, child):
    with DirectoryEvents(env["PIPEWIRE_RUNTIME_DIR"], CREATE) as events:
        child(stack, ["pipewire"], env)
        assert b"pipewire-0" in events.names(timeout=10)

    child(stack, ["wireplumber", "--profile", "policy"], env)


def start_frontend(stack, env, child):
    bus = Bus(env["DBUS_SESSION_BUS_ADDRESS"])
    stack.callback(bus.close)
    bus.wait_owner("org.freedesktop.impl.portal.desktop.wm")
    frontend = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-desktop-portal"
    child(stack, [frontend], env)
    bus.wait_owner(DESKTOP)


def click(desktop, x, y):
    desktop.pointer(
        f"move {round(x * 1.15)} {round(y * 1.15)}", "button left down", "button left up"
    )


def share_window(desktop):
    bus = Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])

    try:
        bus.call("Register", "sa{sv}", ("org.stilra.Journey", {}), "org.freedesktop.host.portal.Registry")
        token = None

        for mode, source in ((2, 3), (4, 3), (2, 1)):
            desktop.step("share foot and monitor through the picker")
            cast = Cast(bus)
            opts = {
                "types": ("u", source),
                "cursor_mode": ("u", mode),
                "multiple": ("b", False),
                "persist_mode": ("u", 2),
            }
            restore = mode == 4

            if restore:
                opts["restore_token"] = ("s", token)

            bus.request("SelectSources", "oa{sv}", (cast.session,), opts)

            with ThreadPoolExecutor(max_workers=1) as worker:
                result = worker.submit(bus.request, "Start", "osa{sv}", (cast.session, ""), {})

                if not restore:
                    desktop.mapped(b'namespace="wm-share"')

                    if source == 3:
                        click(desktop, 460, 178)
                        click(desktop, 425, 330)
                    else:
                        click(desktop, 550, 385)

                    click(desktop, 535, 820)
                    click(desktop, 1310, 820)

                started = result.result()

            if source == 3 and not restore:
                token = started["restore_token"]

            ((node, props),) = started["streams"]
            expected = props["size"][1]
            fd = cast.remote()

            try:
                process = subprocess.Popen(
                    [
                        "share-consumer",
                        "--webrtc",
                        str(fd),
                        str(props.get("pipewire-serial", ("u", node))[1]),
                    ],
                    pass_fds=(fd,),
                    stdout=subprocess.PIPE,
                    text=True,
                    env=desktop.env,
                )
            finally:
                os.close(fd)

            try:
                fmt = next(line for line in process.stdout if line.startswith("format "))
                assert re.match(rf"format {expected[0]}x{expected[1]} fmt=(BGRx|RGBx) ", fmt), fmt
                first = next(line for line in process.stdout if line.startswith("frame "))
                desktop.text("echo shared")
                desktop.key("Return")
                initial = re.search(r" hash=(\w+)", first)[1]
                next(
                    line
                    for line in process.stdout
                    if " hash=" in line and f" hash={initial} " not in line
                )

                if mode == 4:
                    desktop.pointer("move 350 350")
                    before = next(line for line in process.stdout if " cursor=" in line)
                    desktop.pointer("move 470 420")
                    pos = re.search(r" cursor=([^ ]+)", before)[1]
                    next(
                        line
                        for line in process.stdout
                        if " cursor=" in line and f" cursor={pos} " not in line
                    )

                if source == 3:
                    desktop.key("Super+f")
                    next(
                        line
                        for line in process.stdout
                        if line.startswith("format ") and line != fmt
                    )
                    desktop.key("Super+f")
            finally:
                process.terminate()
                process.wait(timeout=10)
                cast.close()

        desktop.step("take a portal screenshot")
        shot = bus.request(
            "Screenshot",
            "sa{sv}",
            ("",),
            {"interactive": ("b", False)},
            interface="org.freedesktop.portal.Screenshot",
        )
        from urllib.parse import unquote, urlsplit

        assert Path(unquote(urlsplit(shot["uri"]).path)).read_bytes().startswith(b"\x89PNG")
    finally:
        bus.close()
