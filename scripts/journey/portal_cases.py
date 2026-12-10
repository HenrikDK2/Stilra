"""Screenshot, color picking and global shortcuts through the private portal."""

import os
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing, contextmanager
from itertools import islice
from pathlib import Path
from urllib.parse import unquote, urlsplit

from jeepney import DBusAddress, MatchRule, new_method_call
from jeepney.low_level import MessageType
from directory_events import CREATE, DirectoryEvents
from layout_flow import FOCUS
from picker_flow import read_png
from pointer_feedback import assert_cursor
from portal_buttons import bind_button_shortcut
from portal_consent import capture_dialog, direct_consent
from portal_rerecord import rerecord_as_buttons
from portal_feedback import assert_crosshair, frontend_restart, portal_button
from session_io import log_lines
from focus_geometry import focused_content_center
from visuals import config_edit, deadline, first_map

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS / "bench"))
from share_real_portal import DESKTOP, Bus, PortalError

SHORTCUTS = "org.freedesktop.portal.GlobalShortcuts"
SCREENSHOT = "org.freedesktop.portal.Screenshot"
GRIM_POLICY = "\napp grim {\n share-direct = allow\n}\n"


def prepare_app_entries(data_home, *extra_suffixes):
    entries = Path(data_home) / "applications"

    for suffix in ("Capture", "Denied", "Picker", *extra_suffixes):
        entry = entries / f"org.stilra.Journey{suffix}.desktop"
        entry.write_text("[Desktop Entry]\nType=Application\nName=Journey Capture\nExec=files\n")


def register_app(bus, suffix="Capture"):
    app_id = "org.stilra.Journey" + suffix
    bus.call("Register", "sa{sv}", (app_id, {}), "org.freedesktop.host.portal.Registry")


@contextmanager
def signals(bus, interface, member, path=None):
    rule = MatchRule(type="signal", interface=interface, member=member, path=path)

    with bus.connection.filter(rule) as queue:
        bus.bus.AddMatch(rule)

        try:
            yield lambda: bus.connection.recv_until_filtered(queue, timeout=10).body
        finally:
            bus.bus.RemoveMatch(rule)


@contextmanager
def next_overlay(desktop, namespace):
    with ExitStack() as stack:
        prior = desktop.log.read_bytes().count(b"\n")
        rows = islice(log_lines(desktop.log, stack), prior, None)
        tag = f'namespace="{namespace}"'.encode()
        yield lambda: next(row for row in rows if b"msg=first map" in row and tag in row)


def screenshot_request(bus):
    return bus.request("Screenshot", "sa{sv}", ("",), {"interactive": ("b", False)}, SCREENSHOT)


def check_screenshot(shot, *, wallpaper=False):
    png = Path(unquote(urlsplit(shot["uri"]).path))
    assert shot["uri"] == png.as_uri(), shot
    data = png.read_bytes()
    assert data.startswith(b"\x89PNG\r\n\x1a\n")
    assert data[16:24] == b"\x00\x00\x07\x80\x00\x00\x04\x38"

    if wallpaper:
        width, _, pixels = read_png(png)
        offset = (120 * width + 120) * 3
        assert pixels[offset : offset + 3] == bytes((34, 96, 142))

    assert png.stat().st_mode & 0o777 == 0o600

    return png


def prepare_activation(root, env):
    gate = root / "portal-gate"
    os.mkfifo(gate, 0o600)
    backend = root / "bin/portal-await-activation"
    backend.write_text('#!/bin/sh\nread -r _ < "$HOME/portal-gate"\nexec wm-portal "$@"\n')
    backend.chmod(0o700)
    env["WM_PORTAL"] = str(backend)
    activate = root / "bin/portal-activate"
    activate.write_text(
        '#!/bin/sh\nset -e\nprintf "start\\n" > "$HOME/portal-gate"\n'
        'wm-portal --ensure\n: > "$HOME/portal-activation-complete"\n'
    )
    activate.chmod(0o700)
    name = "org.freedesktop.impl.portal.desktop.wm"
    (root / "services" / (name + ".service")).write_text(
        f"[D-BUS Service]\nName={name}\nExec={activate}\n"
    )


def activate_portal(root, env):
    daemon = "org.freedesktop.DBus"
    address = DBusAddress("/org/freedesktop/DBus", bus_name=daemon, interface=daemon)
    backend = "org.freedesktop.impl.portal.desktop.wm"

    def call(bus, method, signature, args):
        response = bus.connection.send_and_get_reply(
            new_method_call(address, method, signature, args), timeout=10
        )
        assert response.header.message_type == MessageType.method_return, response.body

        return response.body

    with (
        closing(Bus(env["DBUS_SESSION_BUS_ADDRESS"])) as bus,
        DirectoryEvents(root, CREATE) as events,
    ):
        assert call(bus, "NameHasOwner", "s", (backend,)) == (False,)
        activation = {key: env[key] for key in ("WAYLAND_DISPLAY", "STILRA_SESSION")}
        call(bus, "UpdateActivationEnvironment", "a{ss}", (activation,))
        assert call(bus, "StartServiceByName", "su", (backend, 0)) == (1,)
        assert b"portal-activation-complete" in events.names(timeout=10)


def portal(desktop):
    with config_edit(desktop, lambda config: config + GRIM_POLICY):
        portal_requests(desktop)


def portal_requests(desktop):
    desktop.step("read dark appearance through the Settings portal")

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        settings = "org.freedesktop.portal.Settings"
        appearance = "org.freedesktop.appearance"
        assert bus.call("ReadOne", "ss", (appearance, "color-scheme"), settings) == (("u", 1),)
        (groups,) = bus.call("ReadAll", "as", ([appearance],), settings)
        assert groups[appearance]["color-scheme"] == ("u", 1)
        assert groups[appearance]["accent-color"] == ("(ddd)", (245 / 255, 165 / 255, 36 / 255))

    desktop.step("render a dark GTK dialog using session appearance")

    def dark_dialog(frame):
        # The panel uses the same accent as the focused window.
        center_strip = frame.crop(frame.width // 4, 0, frame.width // 2, frame.height)
        center = focused_content_center(center_strip, FOCUS)

        return center is not None and max(center) < 80

    shortcut = (
        "\nkeybinds {\n Mod+F8 = spawn env GTK_A11Y=none GSK_RENDERER=cairo "
        "zenity --text-info --filename=/dev/null\n}\n"
    )

    with config_edit(desktop, lambda config: config + shortcut):
        started = time.monotonic_ns()
        desktop.key("Super+F8")

        with deadline("GTK dialog did not render dark"):
            first_map(desktop, rb'app_id=Some\("zenity"\)', started)
            desktop.until_frame(dark_dialog)

        desktop.key("Super+d")

    desktop.step("deny a Firefox-style screenshot, then grant it for a different app")

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as denied:
        register_app(denied, "Denied")

        with (
            ThreadPoolExecutor(max_workers=1) as worker,
            next_overlay(desktop, "wm-access") as mapped,
        ):
            result = worker.submit(screenshot_request, denied)
            mapped()
            capture_dialog(desktop, "access-rest")

            # Centered 432 px modal: Deny 807-895, Allow 903-1027, actions at y 523-555.
            try:
                portal_button(desktop, 851, 539)
            finally:
                desktop.pointer("move 979 620", "button left down", "button left up")

            try:
                result.result()
            except PortalError as error:
                assert str(error) == "Screenshot: response 2", error
            else:
                raise AssertionError("Denied screenshot request succeeded")

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(bus)
        desktop.step("hold and release the portal idle inhibitor")
        (handle,) = bus.call(
            "Inhibit",
            "sua{sv}",
            ("", 8, {"reason": ("s", "Presentation")}),
            "org.freedesktop.portal.Inhibit",
        )
        request = DBusAddress(handle, DESKTOP, "org.freedesktop.portal.Request")
        reply = bus.connection.send_and_get_reply(new_method_call(request, "Close"), timeout=5)
        assert reply.header.message_type == MessageType.method_return, reply.body

        with (
            ThreadPoolExecutor(max_workers=1) as worker,
            next_overlay(desktop, "wm-access") as mapped,
        ):
            result = worker.submit(screenshot_request, bus)
            mapped()

            try:
                portal_button(desktop, 965, 539)
            finally:
                desktop.pointer("move 1110 620", "button left down", "button left up")

            first = check_screenshot(result.result())
            original = first.read_bytes()

        desktop.step("repeat the screenshot using the remembered app grant")
        second = check_screenshot(screenshot_request(bus), wallpaper=True)
        assert first != second and first.read_bytes() == original
        first.unlink()
        second.unlink()
        desktop.step("pick a color from the wallpaper")
        point = (120, 120)
        frame = desktop.until_frame(lambda frame: frame.pixel(*point) == (34, 96, 142))

        with (
            ThreadPoolExecutor(max_workers=1) as worker,
            next_overlay(desktop, "wm-share") as mapped,
        ):
            result = worker.submit(bus.request, "PickColor", "sa{sv}", ("",), {}, SCREENSHOT)
            mapped()
            desktop.pointer("move 120 120")
            readout = (200, 294)
            desktop.until_frame(lambda image: image.pixel(*readout) != frame.pixel(*readout))
            assert_crosshair(desktop, *point)
            desktop.pointer("button left down", "button left up")
            picked = result.result()["color"]

        assert all(abs(a * 255 - b) < 1 for a, b in zip(picked, frame.pixel(*point), strict=True))
        bind_shortcut(desktop, bus)
        bind_button_shortcut(desktop, bus)
        rerecord_as_buttons(desktop, bus)
        direct_consent(desktop)

        if hasattr(desktop, "portal_frontend"):
            frontend_restart(desktop, bus)


def bind_shortcut(desktop, bus):
    desktop.step("bind and trigger a global shortcut")
    created = bus.request(
        "CreateSession", "a{sv}", (), {"session_handle_token": ("s", bus.token("keys"))}, SHORTCUTS
    )
    session = created["session_handle"]
    shortcuts = [("capture-test", {"description": ("s", "Capture test")})]

    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = worker.submit(
            bus.request,
            "BindShortcuts",
            "oa(sa{sv})sa{sv}",
            (session, shortcuts, ""),
            {},
            SHORTCUTS,
        )
        mapped()
        capture_dialog(desktop, "shortcuts-rest")
        # One shortcut hides search; Ctrl+F reveals it and the card grows to fit.
        gap = (1089, 552)
        rest = desktop.until_frame(lambda _: True).pixel(*gap)
        desktop.until_frame(
            lambda frame: frame.pixel(*gap) != rest, trigger=lambda: desktop.key("Ctrl+f")
        )
        capture_dialog(desktop, "shortcuts-search")
        desktop.pointer("move 800 493")
        assert_cursor(desktop, 800, 493, "text", "xterm")
        desktop.text("broken")
        desktop.key("Shift+Home")
        desktop.text("capture")
        desktop.key("Return")

        # Search shown: trigger 867-1027 x 457-489, remember row 501-525, actions 545-577.
        try:
            portal_button(desktop, 947, 473)
            portal_button(desktop, 700, 513)
            portal_button(desktop, 851, 561)
            portal_button(desktop, 965, 561)
            desktop.pointer("move 1089 544", "button left down", "button left up")
            desktop.key("Ctrl+Shift+j")
        finally:
            desktop.pointer("move 1110 645", "button left down", "button left up")

        ((shortcut, properties),) = result.result()["shortcuts"]

    assert shortcut == "capture-test"
    assert properties["trigger_description"][1]

    with signals(bus, SHORTCUTS, "Activated") as activated:
        desktop.key("Ctrl+Shift+j")
        handle, identifier, _, _ = activated()
        assert (handle, identifier) == (session, shortcut)

    desktop.step("remove the trigger and keep the empty Remove button inert")
    address = DBusAddress(
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.impl.portal.desktop.wm",
        "org.stilra.PortalShortcuts",
    )

    with next_overlay(desktop, "wm-share") as mapped:
        reply = bus.connection.send_and_get_reply(
            new_method_call(address, "Manage", "s", ("org.stilra.JourneyCapture",)),
            timeout=5,
        )
        assert reply.header.message_type == MessageType.method_return, reply.body
        mapped()

    # Manage: trigger 827-939, Remove 947-1027 at y 441-473; Save 903-1027 at y 497-529.
    capture_dialog(desktop, "shortcuts-manage")
    portal_button(desktop, 987, 457)
    remove = (1130, 522, 10, 8)
    before = desktop.until_frame(lambda _: True).crop(*remove)
    desktop.until_frame(
        lambda frame: frame.crop(*remove).max_difference(before) > 4,
        trigger=lambda: desktop.pointer("move 1135 526", "button left down", "button left up"),
    )
    assert_cursor(desktop, 1135, 526, "default", "left_ptr")
    desktop.pointer("button left down", "button left up")

    with signals(bus, SHORTCUTS, "ShortcutsChanged") as changed:
        desktop.pointer("move 1110 590", "button left down", "button left up")
        handle, ((identifier, properties),) = changed()
        assert (handle, identifier) == (session, shortcut)
        assert not properties.get("trigger_description", ("s", ""))[1]
