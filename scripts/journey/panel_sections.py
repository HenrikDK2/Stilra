"""Check independent Quick Settings sections through real rail input."""

from contextlib import closing
from pathlib import Path

from jeepney.io.blocking import open_dbus_connection

from directory_events import MODIFY, MOVED_TO, DirectoryEvents
from files_cases import appearance, click
from panel_resources import battery_states, exercise as resource_readings
from panel_resources import property_changed, toggle_tray_service, watch_properties
from panel_sound import check_name_tip, sound_controls
from pointer_feedback import assert_cursor
from portal_cases import signals
from shell_cases import changed
from sharing_picker import click as click_logical
from visuals import config_edit, deadline


DRAWER = (96, 530, 365, 550)
WALLPAPER = (34, 96, 142)
PANEL_SCALE = 1.15
PORTAL_SESSION = "org.freedesktop.portal.Session"


def cursor_capture(desktop):
    return config_edit(desktop, lambda config: config + "\napp grim {\n share-direct = allow\n}\n")


def check_button_feedback(desktop, point, outside, area=None, *, reenter=True, before=None):
    """Observe hover and held tint, then cancel even after reentering the target."""
    if desktop.shot:
        return

    x, y = point
    away_x, away_y = outside
    area = area or (x - 11, y - 10, 22, 20)

    if before is None:
        desktop.pointer(f"move {away_x} {away_y}")
        before = desktop.until_frame(lambda _: True).crop(*area)

    with deadline(f"pointer feedback at {point}"):
        desktop.pointer(f"move {x} {y}")
        hover = desktop.region(area, lambda crop: crop.max_difference(before) > 3)
        assert_cursor(desktop, x, y, "pointer", "hand2", "hand1")
        desktop.pointer("button left down")
        desktop.region(area, lambda crop: crop.max_difference(hover) > 2)
        desktop.pointer(f"move {away_x} {away_y}")
        desktop.golden(area, before, tolerance=3)

        if reenter:
            desktop.pointer(f"move {x} {y}")
            desktop.golden(area, hover, tolerance=3)
            desktop.pointer("button left up")
            assert_cursor(desktop, x, y, "pointer", "hand2", "hand1")
        else:
            desktop.pointer("button left up")


def status_point(x, from_bottom):
    return round(x * PANEL_SCALE), 1080 - round(from_bottom * PANEL_SCALE)


def dashboard_controls(desktop, closed, audio):
    desktop.step("prime CPU on tray approach and show full battery charge and resource updates")
    # The dashboard is bottom anchored. Its rows are measured in logical
    # pixels and compositor frames and pointer events use physical pixels.
    bottom = 1080 / 1.15
    top = bottom - (14 + 40 + 2 * 48 + 3 * 60 + 68 + 48 + 14)

    def show_drawer():
        open_drawer(desktop)
        changed(desktop, DRAWER, closed)

    resource_readings(
        desktop,
        round((top + 14) * 1.15),
        lambda: desktop.pointer("move 41 985"),
        show_drawer,
    )

    desktop.step("change dashboard volume and brightness")

    drag_dashboard_slider(desktop, 292, top + 74)
    assert audio.readline().startswith(b"volume ")
    level = desktop.home / "backlight/panel/brightness"
    original = level.read_text()

    with DirectoryEvents(level.parent, MODIFY) as events:
        drag_dashboard_slider(desktop, 312, top + 122)
        next(name for name in events.names() if name == b"brightness")

    assert level.read_text() != original

    if not desktop.shot:
        disabled = status_point(106, bottom - top - 122)
        icon = (disabled[0] - 13, disabled[1] - 13, 26, 26)
        resting = appearance(desktop, icon)
        desktop.pointer(f"move {disabled[0]} {disabled[1]}")
        assert_cursor(desktop, *disabled, "default", "left_ptr")
        click(desktop, *disabled)
        desktop.golden(icon, resting, tolerance=2)

    desktop.step("toggle network and Bluetooth from the dashboard")

    with closing(open_dbus_connection(desktop.env["DBUS_SYSTEM_BUS_ADDRESS"])) as connection:
        watch_properties(connection)

        for x, y in ((126, top + 176), (277, top + 236)):
            point = round(x * 1.15), round(y * 1.15)
            check_button_feedback(desktop, point, (97, point[1]))

        click_logical(desktop, 126, top + 176)
        assert property_changed(
            connection, "org.freedesktop.NetworkManager", "WirelessEnabled"
        ) == (
            "b",
            False,
        )
        click_logical(desktop, 277, top + 236)
        assert property_changed(connection, "org.bluez.Adapter1", "Powered") == ("b", False)

    desktop.key("Escape")
    desktop.golden(DRAWER, closed, tolerance=12)
    check_button_feedback(desktop, (41, 985), (470, 830))
    desktop.until_frame(
        lambda frame: frame.crop(*DRAWER).max_difference(closed) <= 12,
        trigger=lambda: desktop.pointer("move 470 830"),
    )


def drag_dashboard_slider(desktop, x, y):
    if desktop.shot:
        click_logical(desktop, x, y)
        return

    left, top = round(x * 1.15), round(y * 1.15)
    away = (left + 14, top - 26)
    area = (150, top - 8, 226, 16)
    desktop.pointer(f"move {away[0]} {away[1]}")
    before = appearance(desktop, area)

    with deadline("the dashboard slider did not show its hover, drag and release"):
        desktop.pointer(f"move {left} {top}")
        hover = desktop.region(area, lambda crop: crop.max_difference(before) > 3)
        assert_cursor(desktop, left, top, "ew-resize", "sb_h_double_arrow")
        desktop.pointer("button left down")
        pressed = desktop.region(area, lambda crop: crop.max_difference(hover) > 3)
        desktop.pointer(f"move {away[0]} {away[1]}")
        assert_cursor(desktop, *away, "ew-resize", "sb_h_double_arrow")
        desktop.pointer("button left up")
        desktop.region(area, lambda crop: crop.max_difference(pressed) > 3)
        assert_cursor(desktop, *away, "default", "left_ptr")


def saved_permissions(desktop, stop_all_y, stop_visible):
    # One session and one saved grant. The header stays beside the rail chip.
    saved = 267, stop_all_y + round(94 * 1.15)
    back = 128, stop_all_y
    revoke = 402, back[1] + round(54 * 1.15)

    def click_at(point):
        x, y = point
        desktop.pointer(f"move {x} {y}", "button left down", "button left up")

    def check_at(point, outside_x):
        check_button_feedback(desktop, point, (outside_x, point[1]))

    def open_saved():
        with deadline("LIVE did not open saved permissions"):
            desktop.until_frame(
                lambda frame: not stop_visible(frame), trigger=lambda: click_at(saved)
            )

    def go_back(point):
        with deadline("LIVE did not return to sessions"):
            desktop.until_frame(stop_visible, trigger=lambda: click_at(point))

    grants = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/share-grants"
    original = grants.read_bytes()
    desktop.step("open saved permissions from LIVE and go back")
    check_at(saved, 82)

    with deadline("LIVE keyboard did not open saved permissions"):
        desktop.until_frame(
            lambda frame: not stop_visible(frame),
            trigger=lambda: desktop.key("Tab", "Tab", "Tab", "Return"),
        )

    with deadline("LIVE keyboard did not return to sessions"):
        desktop.until_frame(stop_visible, trigger=lambda: desktop.key("Return"))

    desktop.step("revoke the saved share from LIVE")
    open_saved()

    with DirectoryEvents(grants.parent, MOVED_TO) as events:
        check_at(revoke, 350)
        click_at(revoke)
        next(name for name in events.names(timeout=5) if name == b"share-grants")

    assert grants.read_bytes() != original

    with deadline("the revoked permission stayed visible"):
        x, y = revoke
        desktop.region(
            (x - 8, y - 5, 16, 10),
            lambda crop: max(crop.data) < 150,
        )

    go_back(back)


def stop_from_panel(desktop, cast, *, all_sessions):
    stop_x = round((80 + 320 - 12 - 28) * PANEL_SCALE)

    # The LIVE chip moves vertically as service indicators change.

    def live_row(frame):
        return next((y for y in range(430, 940) if is_rose(frame.pixel(41, y))), None)

    def stop_row(frame):
        def red_label(y):
            return any(is_rose(frame.pixel(x, y)) for x in range(stop_x - 8, stop_x + 9))

        first = next((y for y in range(400, 960) if red_label(y)), None)

        if first is None or all_sessions:
            return first

        following = range(first + 30, first + 70)

        return next((y for y in following if red_label(y)), None)

    def is_rose(rgb):
        red, green, blue = rgb

        return red > green + 35 and red > blue + 15

    with signals(cast.bus, PORTAL_SESSION, "Closed", cast.session) as closed:
        rail = desktop.until_frame(lambda frame: live_row(frame) is not None)
        y = live_row(rail) + 10
        check_button_feedback(desktop, (41, y), (77, y))
        desktop.pointer(f"move 41 {y}", "button left down", "button left up")
        popup = desktop.until_frame(lambda frame: stop_row(frame) is not None)

        if all_sessions:
            assert abs(stop_row(popup) + 5 - (live_row(rail) + 28)) <= 10

        y = stop_row(popup) + 5

        if all_sessions:
            saved_permissions(desktop, y, lambda frame: stop_row(frame) is not None)
        else:
            desktop.step("reveal the full share name by hover and keyboard focus")
            check_name_tip(desktop, (116, y - 33, 250, 22), (178, y), (92, y), ("Tab", "Tab"))

        check_button_feedback(desktop, (stop_x, y), (140, y))
        desktop.pointer(f"move {stop_x} {y}", "button left down", "button left up")
        closed()


def open_drawer(desktop):
    x, y = map(desktop.shot.px, (41, 985)) if desktop.shot else (41, 985)
    click(desktop, x, y)


def click_status(desktop, x, from_bottom):
    click_logical(desktop, x, 1080 / PANEL_SCALE - from_bottom)


def open_tray_section(desktop, x, from_bottom):
    _, anchor = status_point(x, from_bottom)
    inside = round(86 * PANEL_SCALE)
    gap = round(76 * PANEL_SCALE)

    return desktop.until_frame(
        lambda shot: (
            shot.pixel(inside, anchor) != WALLPAPER and shot.pixel(gap, anchor) == WALLPAPER
        ),
        trigger=lambda: click_status(desktop, x, from_bottom),
    )


def dismiss_with_escape(desktop, closed, name):
    with deadline(f"Escape did not close the {name}"):
        desktop.until_frame(
            lambda shot: shot.crop(*DRAWER).max_difference(closed) <= 12,
            trigger=lambda: desktop.key("Escape"),
        )


def tray_sections(desktop, closed):
    sections = (
        ("Wi-Fi", 22, 224),
        ("Ethernet", 50, 224),
        ("VPN", 22, 196),
        ("Bluetooth", 50, 196),
        ("Sound", 22, 168),
        ("Brightness", 50, 168),
        ("Notifications", 22, 140),
        ("Battery", 50, 140),
    )

    def check_closed_after_hover():
        # Clear any rail tooltip without dismissing an accidentally opened section.
        desktop.until_frame(
            lambda frame: frame.crop(*DRAWER).max_difference(closed) <= 12,
            trigger=lambda: desktop.pointer("move 470 830"),
        )

    for name, x, from_bottom in sections:
        desktop.step(f"open only the {name} section from the rail")

        with deadline(f"the {name} rail button did not open only its section"):
            point = status_point(x, from_bottom)
            check_button_feedback(desktop, point, (77, point[1]))
            check_closed_after_hover()
            open_tray_section(desktop, x, from_bottom)

        if name == "Battery":
            battery_states(desktop, point)
        elif name == "Sound":
            sound_controls(desktop)

        if name in ("Wi-Fi", "Ethernet", "VPN", "Bluetooth"):
            toggle_tray_service(desktop, name)

        dismiss_with_escape(desktop, closed, f"{name} section")

    desktop.step("switch between rail sections and dismiss by clicking the same button")
    open_tray_section(desktop, 50, 140)
    open_tray_section(desktop, 22, 168)
    click_status(desktop, 22, 168)
    check_closed_after_hover()

    for entry, trigger in (
        ("rail chevron", lambda: open_drawer(desktop)),
        ("Super+S", lambda: desktop.key("Super+s")),
    ):
        desktop.step(f"open the full dashboard from a section with {entry}")
        open_tray_section(desktop, 50, 140)
        desktop.until_frame(lambda shot: shot.pixel(99, 640) != WALLPAPER, trigger=trigger)
        dismiss_with_escape(desktop, closed, f"dashboard opened with {entry}")


def calendar_feedback(desktop, frame):
    if not desktop.shot:
        nav_y = frame.height - 262
        title = (100, nav_y - 15, 150, 30)
        original = frame.crop(*title)
        next_month = (400, nav_y)
        previous = (363, nav_y)
        today = (310, nav_y)
        padding = (100, nav_y - 40)
        desktop.pointer(f"move {today[0]} {today[1]}")
        assert_cursor(desktop, *today, "default", "left_ptr")
        check_button_feedback(desktop, next_month, padding)
        desktop.golden(title, original, tolerance=3)
        click(desktop, *next_month)
        desktop.region(title, lambda crop: crop.max_difference(original) > 15)
        check_button_feedback(desktop, previous, padding)
        click(desktop, *previous)
        desktop.golden(title, original, tolerance=3)
        click(desktop, *next_month)
        desktop.region(title, lambda crop: crop.max_difference(original) > 15)
        check_button_feedback(desktop, today, padding)
        click(desktop, *today)
        desktop.golden(title, original, tolerance=3)

        day = (258, frame.height - 169)
        day_area = (day[0] - 12, day[1] - 12, 24, 24)
        check_button_feedback(desktop, day, padding, day_area)
        hover = desktop.until_frame(lambda _: True).crop(*day_area)
        click(desktop, *day)
        desktop.region(day_area, lambda crop: crop.max_difference(hover) > 6)
