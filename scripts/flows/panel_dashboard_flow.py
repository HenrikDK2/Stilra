"""Dashboard tile, slider, media and notification interactions against the service fixtures.

Each flow starts only the fixtures it needs; the dashboard then holds just their rows.
"""

from panel_dashboard_geometry import Dashboard
from panel_fixture import HEIGHT, started
from panel_geometry import chevron_center

ALL_SERVICES = ("nm", "bluez", "power", "mpris", "notify")


def open_dashboard(fixture, layout, *probes):
    """Opens the dashboard; returns once every probe point shows painted content."""
    # The rail paints once the panel listens for keys.
    fixture.rail_ready(chevron_center(HEIGHT))
    fixture.key("Super+s")
    fixture.until(lambda frame: all(fixture.has_icon(frame, point) for point in probes))

    return layout


def changed(fixture, point, act):
    """Runs `act`, then blocks until the 19 px square around `point` repaints differently."""
    before = fixture.region(fixture.frame(), point)
    act()
    fixture.until(lambda frame: fixture.region(frame, point) != before)


def panel_dashboard_shot():
    """Review frame: the dashboard with every tile, the slider, media and notifications."""
    with started(*ALL_SERVICES) as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=5, sliders=1)
        open_dashboard(
            fixture,
            layout,
            layout.tile(0),
            layout.tile(3),
            layout.slider_icon(),
            layout.media_button("play"),
            layout.row_center("notifications"),
        )
        fixture.shot("dashboard-full")


def panel_detail_shot():
    """Review frames: Wi-Fi and notification details next to the dashboard."""
    with started(*ALL_SERVICES) as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=5, sliders=1)
        probes = (layout.tile(0), layout.tile(3), layout.row_center("notifications"))
        open_dashboard(fixture, layout, *probes)
        wifi = layout.tile_chevron(0)
        fixture.pointer.click(wifi)
        fixture.until(lambda frame: fixture.has_icon(frame, (500, layout.tile(0)[1])))
        fixture.shot("detail-wifi")

        fixture.key("Escape")
        fixture.pointer.click(layout.row_center("notifications"))
        row_y = layout.row_center("notifications")[1]
        fixture.until(lambda frame: fixture.has_icon(frame, (500, row_y)))
        fixture.shot("detail-notifications")


def open_wifi_detail(fixture):
    """Dashboard with the Wi-Fi network list open; the list holds Home, Guest, Neighbor."""
    layout = Dashboard(HEIGHT, toggles=4, media=False)
    open_dashboard(fixture, layout, layout.tile(0), layout.tile(1))
    fixture.pointer.click(layout.tile_chevron(0))
    row = (500, layout.tile(0)[1])
    fixture.until(lambda frame: fixture.has_icon(frame, row))


def panel_wifi_connect_open():
    """Enter on an open network connects without a password."""
    with started("nm") as fixture:
        open_wifi_detail(fixture)
        fixture.key("Down", "Return")
        fixture.event(rb"^nm connect Guest open")


def panel_wifi_password():
    """A secured unsaved network asks for its password; Enter connects with it."""
    with started("nm") as fixture:
        open_wifi_detail(fixture)
        fixture.key("Down", "Down", "Return")
        fixture.key(*"hunterpw", "Return")
        fixture.event(rb"^nm connect Neighbor psk=hunterpw")


def panel_clear_all():
    """Clear all dismisses every open notification."""
    with started("notify") as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=1, media=False)
        open_dashboard(fixture, layout, layout.row_center("notifications"))
        fixture.pointer.click(layout.row_center("notifications"))
        # The popup is bottom aligned: its selected first entry sits above the row center.
        row = (570, layout.row_center("notifications")[1] - 22)
        fixture.until(lambda frame: fixture.has_icon(frame, row))
        # Each entry is a summary, an optional body, its actions and Mark read: Backup 3
        # rows, Updates 5, Mail 3. Clear all follows them.
        fixture.key(*["Down"] * 11)

        # The notifications row shows the newest open entry until Clear all empties it.
        title = (200, layout.row_center("notifications")[1] - 9)
        changed(fixture, title, lambda: fixture.key("Return"))


def panel_dashboard_media():
    """The media card buttons send Previous, PlayPause and Next to the player."""
    with started("mpris") as fixture:
        layout = Dashboard(HEIGHT, toggles=1)
        play = layout.media_button("play")
        open_dashboard(fixture, layout, play)

        for name, event in (
            ("prev", rb"^mpris previous"),
            ("play", rb"^mpris playpause"),
            ("next", rb"^mpris next"),
        ):
            fixture.pointer.click(layout.media_button(name))
            fixture.event(event)
            # The player answers with its new state; the card repaints before the next click.
            fixture.frame_ready()


def panel_dashboard_tiles():
    """Tile bodies toggle Wi-Fi, Bluetooth and Do not disturb."""
    with started("nm", "bluez") as fixture:
        layout = Dashboard(HEIGHT, toggles=5, media=False)
        wifi, bluetooth, dnd = layout.tile(0), layout.tile(3), layout.tile(4)
        open_dashboard(fixture, layout, wifi, bluetooth)

        changed(fixture, wifi, lambda: fixture.pointer.click(wifi))
        fixture.event(rb"^nm wifi off")
        changed(fixture, bluetooth, lambda: fixture.pointer.click(bluetooth))
        fixture.event(rb"^bluez power off")
        changed(fixture, dnd, lambda: fixture.pointer.click(dnd))


def panel_dashboard_slider():
    """Dragging the brightness track sets the level live; the wheel moves it by 5 %."""
    with started("power") as fixture:
        layout = Dashboard(HEIGHT, toggles=1, sliders=1, media=False)
        open_dashboard(fixture, layout, layout.slider_icon())

        def level():
            return int(fixture.event(rb"^brightness \d+").split()[1])

        # The press sets the level under the pointer, the move sets it live; the knob
        # center sits a few percent inside the track ends.
        fixture.pointer.drag(layout.track(fraction=0.5), layout.track(fraction=0.8))
        pressed = level()
        dragged = level()
        assert 40 <= pressed <= 50, pressed
        assert 70 <= dragged <= 85, dragged

        def knob_x(frame):
            """Mean x of the dark knob pixels on the track row, or 0 without a knob."""
            left, y = layout.track(fraction=0)
            right, _ = layout.track(fraction=1)
            dark = [x for x in range(left - 10, right + 10) if max(fixture.pixel(frame, x, y)) < 80]

            return sum(dark) / len(dark) if dark else 0

        # The wheel steps from the level the row shows, so wait for the knob to arrive.
        resting = fixture.until(lambda frame: knob_x(frame) > layout.track(fraction=0.7)[0])
        before = knob_x(resting)
        fixture.pointer.scroll(layout.track(fraction=0.8), "up")
        up = level()
        assert up == dragged + 5, (dragged, up)
        fixture.until(lambda frame: knob_x(frame) > before + 4)
