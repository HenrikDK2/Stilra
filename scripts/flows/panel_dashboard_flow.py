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
