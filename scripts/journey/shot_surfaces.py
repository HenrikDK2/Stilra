"""Drive capture states with the host journey's apps, input and service peers."""

from contextlib import closing

from dock_previews import dock_previews
from files_cases import ROW
from files_drag_trash import click, seed_trash
from files_fixture import fixture_png
from files_launch import file_window
from files_properties import ACCENT
from files_properties_window import open_properties
from files_views import context_menu
from microphone_case import shot_mic_muted
from panel_cases import open_dock_menu, open_drawer
from panel_resources import update_battery
from panel_sections import status_point
from panel_tray import tray
from polkit_cases import polkit
from screenshot import drag, editor
from seek_shot import capture as seek
from sharing import (
    LONG_CAPTURER,
    MONITOR,
    Bus,
    Cast,
    consumer,
    register_app,
    start_cast,
    stream_format,
)
from shell_cases import lock, osd
from shot_sections import TRAY_SECTIONS


def panel_environment(env, state):
    if state == "sound-motion":
        env.update(WM_TEST_ANIMATIONS="on", WM_TEST_TIME_SCALE="1")

    if state.startswith("brightness"):
        levels = {"brightness-half": "050", "brightness-full": "100", "brightness-min": "000"}
        env["WM_TEST_PANEL_DEFAULT_BRIGHTNESS"] = levels.get(state, "056")

    if state == "rail-sparse":
        env["WM_TEST_PANEL_SPARSE"] = "yes"

    if state == "mic-muted":
        env.update(WM_TEST_PANEL_AUDIO_INPUTS="yes", WM_TEST_PANEL_MIC_MUTED="yes")

    if state in (
        "sound-details",
        "sound-applications",
        "sound-no-applications",
        "sound-usb-input",
        "drawer-sound",
        "drawer-sound-applications",
        "drawer-mic",
        "drawer-sound-long",
    ):
        env["WM_TEST_PANEL_AUDIO_INPUTS"] = "yes"
        presets = {
            "drawer-sound-long": "long-names",
            "sound-details": "four-outputs",
            "sound-no-applications": "silent",
            "sound-usb-input": "usb",
        }
        env["WM_TEST_PANEL_AUDIO_PREVIEW"] = presets.get(state, "playing")


BATTERY_STATES = {
    "charging": (False, 1, 72.0, 0, 2100),
    "full-charge": (False, 4, 100.0, 0, 0),
    "plugged": (False, 5, 80.0, 0, 0),
    "estimate-unavailable": (True, 2, 72.0, 0, 0),
}


def panel(desktop):
    shot = desktop.shot

    if shot.state == "tray-menu":
        return tray(desktop)

    if shot.state == "dock-preview":
        return dock_previews(desktop)

    before = desktop.until_frame(lambda _: True)

    if shot.state in ("rail", "rail-sparse"):
        return shot.save(before, (0, 0, 84, 1080))

    if shot.state == "mic-muted":
        return shot_mic_muted(desktop)

    if shot.state.startswith("drawer"):
        return shot_drawer(desktop, before)

    if shot.state.startswith("sound"):
        return shot_sound(desktop, before)

    tray_state = "media" if shot.state == "media-name" else shot.state
    tray_state = tray_state.removesuffix("-switched")

    if shot.state.startswith("battery-"):
        return shot_battery(desktop, before)

    if point := TRAY_SECTIONS.get(
        "brightness" if tray_state.startswith("brightness") else tray_state
    ):
        x, y = status_point(*point)
        frame = shot.changed(
            desktop, before, (110, y - 18, 245, 36), lambda: click(desktop, shot.px(x), shot.px(y))
        )
        top = max(0, y - 170)

        if shot.state == "media-name":
            frame = shot_tip(desktop, frame, (104, 846, 322, 85), (185, 944))

        if shot.state.endswith("-switched"):
            frame = shot_switch(desktop, frame, tray_state, y)

        return shot.save(frame, (0, top, 460, 1080 - top))

    frame = shot.changed(desktop, before, (100, 140, 180, 90), lambda: open_dock_menu(desktop))
    shot.save(frame, (0, 80, 410, 260))


def shot_switch(desktop, before, tray_state, y):
    sample = desktop.shot.rect((328, max(0, y - 180), 64, 210))
    previous = before.crop(*sample)
    accent = bytes((245, 165, 36)) * 6
    enabled = tray_state in ("vpn", "notifications")

    return desktop.until_frame(
        lambda frame: (
            frame.crop(*sample).max_difference(previous) > 24
            and (accent in frame.crop(*sample).data) == enabled
        ),
        trigger=lambda: desktop.key("Tab", "Return"),
    )


def shot_drawer(desktop, before):
    shot = desktop.shot
    body = (105, 350, 370, 705)
    frame = shot.changed(desktop, before, body, lambda: open_drawer(desktop))
    dropdown = {
        "drawer-wifi": (305, 753),
        "drawer-ethernet": (531, 753),
        "drawer-vpn": (305, 822),
        "drawer-bluetooth": (531, 822),
        "drawer-notifications": (531, 1037),
    }

    if point := dropdown.get(shot.state):
        x, y = point
        frame = shot.changed(
            desktop, frame, (108, 284, 352, 440), lambda: click(desktop, shot.px(x), shot.px(y))
        )

    if shot.state.startswith("drawer-sound"):
        frame = shot.changed(
            desktop, frame, (108, 284, 352, 224), lambda: desktop.key("Shift+Right")
        )

        if shot.state == "drawer-sound-applications":
            frame = shot.changed(desktop, frame, (108, 284, 352, 224), lambda: desktop.key("Right"))

    shot.save(frame, (0, 235, 640, 845))


def shot_sound(desktop, before):
    shot = desktop.shot
    x, y = status_point(22, 168)

    if shot.state == "sound-motion":
        frame = sound_motion(desktop, before, x, y)
        return shot.save(frame, (0, y - 42, 565, 1080 - y + 42))

    frame = shot.changed(
        desktop, before, (110, y - 22, 390, 52), lambda: click(desktop, shot.px(x), shot.px(y))
    )

    if shot.state != "sound":
        if shot.scale == "1.15":
            desktop.key("Shift+Right")
        else:
            click(desktop, shot.px(523), shot.px(y))

        frame = shot.changed(desktop, frame, (300, 969, 245, 70))

        if shot.state in ("sound-applications", "sound-no-applications"):
            frame = shot.changed(
                desktop, frame, (130, y + 51, 385, 60), lambda: desktop.key("Right")
            )

        if shot.state == "sound-name":
            frame = shot_tip(desktop, frame, (150, 902, 310, 31), (186, 956))

        return shot.save(frame, (0, 715, 565, 365))

    shot.save(frame, (0, y - 42, 565, 1080 - y + 42))


def shot_battery(desktop, before):
    shot = desktop.shot
    x, y = status_point(*TRAY_SECTIONS["battery"])
    state = shot.state.removeprefix("battery-").removesuffix("-closed")
    closed = shot.state.endswith("-closed")
    bounds = (0, y - 48, 460, 110)

    if not closed:
        before = shot.changed(
            desktop, before, (110, y - 18, 245, 36), lambda: click(desktop, shot.px(x), shot.px(y))
        )

    area = (x - 11, y - 11, 22, 22) if closed else (90, y - 15, 320, 30)
    frame = shot.changed(
        desktop, before, area, lambda: update_battery(desktop, BATTERY_STATES[state])
    )
    shot.save(frame, bounds)


def shot_tip(desktop, before, bounds, point):
    shot = desktop.shot
    x, y = map(shot.px, point)

    return shot.changed(desktop, before, bounds, lambda: desktop.pointer(f"move {x} {y}"))


def sound_motion(desktop, before, x, y):
    shot = desktop.shot
    near, far = [(shot.px(column), shot.px(y)) for column in (110, 512)]

    def toggle():
        click(desktop, shot.px(x), shot.px(y))

    def partial(frame):
        return frame.pixel(*near) != before.pixel(*near) and frame.pixel(*far) == before.pixel(*far)

    def open_at_rest(frame):
        return frame.pixel(*far) != before.pixel(*far)

    desktop.until_frame(partial, trigger=toggle)
    desktop.until_frame(open_at_rest)
    desktop.until_frame(partial, trigger=toggle)

    return desktop.until_frame(open_at_rest, trigger=toggle)


def files(desktop):
    shot = desktop.shot
    folder = desktop.home / "Pictures"
    folder.mkdir(exist_ok=True)
    (folder / "Albums").mkdir()
    (folder / "Landscape.png").write_bytes(fixture_png((125, 135, 125)))
    (folder / "Notes.txt").write_text("Notes")
    env = desktop.env | {"WM_FILES_TRACE": "1"}
    config = None
    ready = [b"files-symbols-ready"]

    if shot.state == "grid":
        config = desktop.home / "files-grid.conf"
        config.write_text("files {\n view = grid\n}\n")
        ready.append(b"files-tile-symbols-ready")

    if shot.state == "trash":
        (folder, _) = seed_trash(env)

    with file_window(desktop, folder, env, config, ready=ready) as (_, trace, _):
        trace(b"files-presented")

        if shot.state == "context-menu":
            x, y = map(shot.px, ROW)
            frame = context_menu(desktop, (x, y), trace)
            return shot.save(frame, (ROW[0] - 25, ROW[1] - 25, 490, 630))

        if shot.state.startswith("properties-"):
            return properties(desktop, trace)

        shot.save(desktop.until_frame(lambda _: True), (82, 0, 1838, 1080), left_aligned=True)


def properties(desktop, trace):
    shot = desktop.shot
    tabs = ("General", "Permissions", "Details", "Storage")
    tab = tabs.index(shot.state.removeprefix("properties-").capitalize())
    open_properties(desktop, "Home", "Down")

    if tab:
        desktop.key(*(["Ctrl+Tab"] * tab))

    trace(f"files-properties-frame tab={tabs[tab]}".encode())
    # The active tab draws a continuous accent underline under its label.
    area = shot.rect((729 + 129 * tab, 327, 76, 80))
    frame = desktop.until_frame(lambda frame: ACCENT * shot.px(58) in frame.crop(*area).data)
    shot.save(frame, (638, 144, 730, 810))


def screenshot(desktop):
    shot = desktop.shot

    def press(x, y):
        click(desktop, shot.px(x), shot.px(y))

    with editor(desktop):
        before = desktop.until_frame(lambda _: True)
        frame = before

        if shot.state == "options":
            frame = shot.changed(desktop, frame, (1085, 885, 70, 50), lambda: press(1143, 1025))
        elif shot.state == "editor":
            frame = shot.changed(
                desktop,
                before,
                (700, 600, 16, 280),
                lambda: drag(desktop, *map(shot.px, (690, 600, 1225, 880))),
            )

        shot.save(frame, (560, 535, 800, 545))

        if shot.state == "options":
            desktop.key("Escape")

        desktop.key("Escape")


def screenshare(desktop):
    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        name_tip = desktop.shot.state == "live-name"
        register_app(bus, LONG_CAPTURER if name_tip else "Capture")
        cast = Cast(bus)

        try:
            started = start_cast(desktop, cast, MONITOR, None)

            if desktop.shot.state in ("live", "live-name", "live-permissions"):
                ((node, props),) = started["streams"]

                with consumer(desktop, cast, node, props) as lines:
                    stream_format(lines)
                    shot_live(desktop)
        finally:
            cast.close()


def shot_live(desktop):
    shot = desktop.shot

    def rose(frame, x, y):
        r, g, b = frame.pixel(shot.px(x), shot.px(y))
        return r > g + 35 and r > b + 15

    def live_row(frame):
        return next((y for y in range(430, 940) if rose(frame, 41, y)), None)

    rail = desktop.until_frame(lambda frame: live_row(frame) is not None)
    anchor = live_row(rail) + 10
    header = range(anchor - 4, anchor + 31)

    def stop_all_visible(frame):
        return any(rose(frame, x, y) for y in header for x in range(390, 424))

    frame = desktop.until_frame(
        stop_all_visible,
        trigger=lambda: click(desktop, shot.px(41), shot.px(anchor)),
    )

    if shot.state == "live-name":
        y = next(
            y
            for y in range(anchor + 54, anchor + 88)
            if any(rose(frame, x, y) for x in range(405, 424))
        )
        frame = shot_tip(desktop, frame, (116, y - 28, 302, 26), (178, y + 4))

    if shot.state == "live-permissions":
        body = shot.px(100), shot.px(anchor)
        frame = desktop.until_frame(
            lambda frame: frame.pixel(*body) != rail.pixel(*body) and not stop_all_visible(frame),
            trigger=lambda: desktop.key("Tab", "Tab", "Tab", "Return"),
        )

    shot.save(frame, (0, anchor - 42, 475, 220))


DRIVERS = {
    "seek": seek,
    "panel": panel,
    "files": files,
    "screenshot": screenshot,
    "screenshare": screenshare,
    "polkit": polkit,
    "nm-secret": polkit,
    "lock": lock,
    "osd": osd,
}
