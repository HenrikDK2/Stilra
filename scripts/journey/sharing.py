"""Screen sharing through the private desktop portal and PipeWire."""

import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing, contextmanager
from itertools import islice
from pathlib import Path
from urllib.parse import unquote, urlsplit

from directory_events import CREATE, DirectoryEvents
from frame_pixels import Frame
from jeepney import MatchRule
from session_io import log_lines

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS / "bench"))
from share_real_portal import DESKTOP, Bus, Cast, PortalError


def prepare(root, env):
    share = root / "share"
    config = share / "xdg-desktop-portal"
    portals = config / "portals"
    portals.mkdir(parents=True)
    source = SCRIPTS.parent / "packages/wm/wm-portal/data"
    shutil.copy(source / "wm.portal", portals)
    shutil.copy(source / "wm-portals.conf", config)

    services = root / "services"
    services.mkdir()
    permission_store = Path(os.environ["XDG_DESKTOP_PORTAL_LIBEXEC"]) / "xdg-permission-store"
    name = "org.freedesktop.impl.portal.PermissionStore"
    (services / (name + ".service")).write_text(
        f"[D-BUS Service]\nName={name}\nExec={permission_store}\n"
    )
    env.update(
        XDG_DATA_DIRS=os.pathsep.join((str(share), env.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share")),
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


def register_app(desktop, bus, suffix="Capture"):
    app_id = "org.stilra.Journey" + suffix
    entries = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    entry = entries / (app_id + ".desktop")
    entry.write_text("[Desktop Entry]\nType=Application\nName=Journey Capture\nExec=files\n")
    bus.call("Register", "sa{sv}", (app_id, {}), "org.freedesktop.host.portal.Registry")


SESSION = "org.freedesktop.portal.Session"
SHORTCUTS = "org.freedesktop.portal.GlobalShortcuts"
SCREENSHOT = "org.freedesktop.portal.Screenshot"
MONITOR = 1
WINDOW = 2
CURSOR_METADATA = 4
PERSISTENT = 2


@contextmanager
def signals(bus, interface, member, path=None):
    rule = MatchRule(type="signal", interface=interface, member=member, path=path)

    with bus.connection.filter(rule) as queue:
        bus.bus.AddMatch(rule)

        try:
            yield lambda: bus.connection.recv_until_filtered(queue, timeout=10).body
        finally:
            bus.bus.RemoveMatch(rule)


def start_cast(desktop, cast, source, token):
    options = {
        "types": ("u", source),
        "cursor_mode": ("u", CURSOR_METADATA),
        "multiple": ("b", False),
        "persist_mode": ("u", PERSISTENT),
    }

    if token:
        options["restore_token"] = ("s", token)

    cast.bus.request("SelectSources", "oa{sv}", (cast.session,), options)

    if token:
        return cast.bus.request("Start", "osa{sv}", (cast.session, ""), {})

    # Wait for the painted dialog before selecting a card. The overlay's first
    # map can precede the frame shown to the user.
    area = (323, 107, 12, 12)
    original = desktop.until_frame(lambda _: True).crop(*area)

    with ThreadPoolExecutor(max_workers=1) as worker:
        result = worker.submit(cast.bus.request, "Start", "osa{sv}", (cast.session, ""), {})
        desktop.mapped(b'namespace="wm-share"')
        desktop.region(area, lambda frame: frame.max_difference(original) > 24)
        card = (425, 330) if source == WINDOW else (550, 385)
        click(desktop, *card)

        if source == WINDOW:
            click(desktop, 1190, 550)
            click(desktop, 535, 820)

        # Inside the enabled Share button, away from its text.
        desktop.golden((1449, 939, 6, 6), Frame.solid(6, 6, (245, 165, 36)), tolerance=2)
        click(desktop, 1310, 820)

        return result.result()


@contextmanager
def consumer(desktop, cast, node, props, *, webrtc=True):
    fd = cast.remote()

    try:
        process = subprocess.Popen(
            ["share-consumer", *(["--webrtc"] if webrtc else []), str(fd),
             str(props.get("pipewire-serial", ("u", node))[1])],
            pass_fds=(fd,), stdout=subprocess.PIPE, text=True, env=desktop.env,
        )
    finally:
        os.close(fd)

    try:
        yield process.stdout
    finally:
        process.terminate()
        process.wait(timeout=10)
        process.stdout.close()


def stream_format(lines):
    line = next(line for line in lines if line.startswith("format "))
    match = re.fullmatch(r"format (\d+)x(\d+) fmt=(BGRx|BGRA|RGBx|RGBA) modifier=(\S+)\n", line)
    assert match, line

    return (int(match[1]), int(match[2])), match[4]


def frame_value(lines, field, previous=None):
    for line in lines:
        match = re.search(rf" {field}=([^ \n]+)", line)

        if line.startswith("frame ") and match and match[1] != previous:
            return match[1]

    raise AssertionError(f"PipeWire consumer exited waiting for {field}")


def exercise_window(desktop, lines, size):
    desktop.step("redraw the shared Files window")
    initial = frame_value(lines, "hash")
    desktop.key("Ctrl+l")
    changed = frame_value(lines, "hash", initial)
    desktop.key("Escape")
    frame_value(lines, "hash", changed)

    desktop.step("resize the shared window and wait for its new PipeWire format")
    desktop.key("Super+f")
    resized, _ = stream_format(lines)
    assert resized != size, resized
    frame_value(lines, "hash")

    desktop.step("move the cursor over the shared window")
    desktop.pointer("move 650 350")
    before = tuple(map(int, frame_value(lines, "cursor").split(",")))
    desktop.pointer("move 770 420")
    after = tuple(map(int, frame_value(lines, "cursor", ",".join(map(str, before))).split(",")))
    assert all(
        abs(end - start - difference) <= 3
        for start, end, difference in zip(before, after, (120, 70), strict=True)
    ), (before, after)
    desktop.key("Super+f")


def stop_from_panel(desktop, cast):
    # The LIVE chip moves vertically as service indicators change.
    def live_row(frame):
        return next(
            (y for y in range(430, 940) if is_rose(frame.pixel(41, y))), None
        )

    def stop_row(frame):
        return next(
            (y for y in range(400, 960) if is_rose(frame.pixel(410, y))), None
        )

    def is_rose(rgb):
        red, green, blue = rgb

        return red > green + 35 and red > blue + 15

    with signals(cast.bus, SESSION, "Closed", cast.session) as closed:
        rail = desktop.until_frame(lambda frame: live_row(frame) is not None)
        y = live_row(rail) + 10
        desktop.pointer(f"move 41 {y}", "button left down", "button left up")
        popup = desktop.until_frame(lambda frame: stop_row(frame) is not None)
        y = stop_row(popup) + 5
        desktop.pointer(f"move 410 {y}", "button left down", "button left up")
        closed()


def share_window(desktop):
    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(desktop, bus)
        token = None

        for source, restore in ((WINDOW, False), (WINDOW, True), (MONITOR, False)):
            desktop.step("restore window share" if restore else f"pick source type {source}")
            cast = Cast(bus)

            try:
                started = start_cast(desktop, cast, source, token if restore else None)

                if source == WINDOW:
                    token = started["restore_token"]
                    assert token

                ((node, props),) = started["streams"]
                expected = props["size"][1]
                assert props["source_type"] == ("u", source), props

                # The restored window exercises a modifierless consumer after
                # the first session offered LINEAR with a MemFd fallback.
                with consumer(desktop, cast, node, props, webrtc=not restore) as lines:
                    size, modifier = stream_format(lines)
                    assert all(
                        abs(pixels - logical * 1.15) <= 5
                        for pixels, logical in zip(size, expected, strict=True)
                    ), (size, expected)
                    assert modifier in (("none",) if restore else ("none", "0x0")), modifier

                    if source == WINDOW and not restore:
                        exercise_window(desktop, lines, size)
                    elif not restore:
                        frame_value(lines, "hash")
                    else:
                        frame_value(lines, "size", "0")

                    if restore:
                        stop_from_panel(desktop, cast)
            finally:
                cast.close()


@contextmanager
def next_overlay(desktop, namespace):
    with ExitStack() as stack:
        prior = desktop.log.read_bytes().count(b"\n")
        rows = islice(log_lines(desktop.log, stack), prior, None)
        tag = f'namespace="{namespace}"'.encode()
        yield lambda: next(row for row in rows if b"msg=first map" in row and tag in row)


def screenshot_request(bus):
    return bus.request("Screenshot", "sa{sv}", ("",), {"interactive": ("b", False)}, SCREENSHOT)


def check_screenshot(shot):
    png = Path(unquote(urlsplit(shot["uri"]).path))
    data = png.read_bytes()
    assert data.startswith(b"\x89PNG\r\n\x1a\n")
    assert data[16:24] == b"\x00\x00\x07\x80\x00\x00\x04\x38"
    png.unlink()


def portal(desktop):
    desktop.step("deny a Firefox-style screenshot, then grant it for a different app")

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as denied:
        register_app(desktop, denied, "Denied")

        with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-access") as mapped:
            result = worker.submit(screenshot_request, denied)
            mapped()
            desktop.key("Return")

            try:
                result.result()
            except PortalError as error:
                assert str(error) == "Screenshot: response 2", error
            else:
                raise AssertionError("Denied screenshot request succeeded")

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(desktop, bus)

        with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-access") as mapped:
            result = worker.submit(screenshot_request, bus)
            mapped()
            desktop.key("Tab", "Return")
            check_screenshot(result.result())

        desktop.step("repeat the screenshot using the remembered app grant")
        check_screenshot(screenshot_request(bus))
        desktop.step("pick a color from the wallpaper")
        point = (120, 120)
        frame = desktop.until_frame(lambda frame: frame.pixel(*point) == (34, 96, 142))

        with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
            result = worker.submit(bus.request, "PickColor", "sa{sv}", ("",), {}, SCREENSHOT)
            mapped()
            desktop.pointer("move 120 120")
            readout = (200, 294)
            desktop.until_frame(lambda image: image.pixel(*readout) != frame.pixel(*readout))
            desktop.pointer("button left down", "button left up")
            picked = result.result()["color"]

        assert all(abs(a * 255 - b) < 1 for a, b in zip(picked, frame.pixel(*point), strict=True))
        bind_shortcut(desktop, bus)


def bind_shortcut(desktop, bus):
    desktop.step("bind and trigger a global shortcut")
    created = bus.request(
        "CreateSession", "a{sv}", (), {"session_handle_token": ("s", bus.token("keys"))}, SHORTCUTS
    )
    session = created["session_handle"]
    shortcuts = [("capture-test", {"description": ("s", "Capture test")})]

    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = worker.submit(
            bus.request, "BindShortcuts", "oa(sa{sv})sa{sv}", (session, shortcuts, ""), {}, SHORTCUTS
        )
        mapped()
        desktop.key("Return", "Ctrl+Shift+j", "Tab", "Tab", "Return")
        ((shortcut, properties),) = result.result()["shortcuts"]

    assert shortcut == "capture-test"
    assert properties["trigger_description"][1]

    with signals(bus, SHORTCUTS, "Activated") as activated:
        desktop.key("Ctrl+Shift+j")
        handle, identifier, _, _ = activated()
        assert (handle, identifier) == (session, shortcut)
