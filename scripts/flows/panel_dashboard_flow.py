"""Dashboard tile, slider, media and notification interactions against the service fixtures.

Each flow starts only the fixtures it needs, alongside the wm color controls.
Detail cards open inline under their row (accordion).
"""

from jeepney import DBusAddress, new_method_call
from jeepney.io.blocking import open_dbus_connection

from panel_audio_fixture import SET_STREAM_MUTE, SET_STREAM_VOLUME, sink_input
from panel_dashboard_geometry import (
    CARD_LEVEL,
    CARD_ROW,
    CARD_SECTION,
    CONTENT_X,
    Dashboard,
    card_height,
)
from panel_fixture import HEIGHT, started
from panel_geometry import chevron_center, level_center

ALL_SERVICES = ("nm", "bluez", "power", "mpris", "notify")
# Fixture networks: Home, Guest, Neighbor.
WIFI_ROWS = 3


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


def row_icon(layout, index):
    """Leading icon of card row `index`."""
    _, y = layout.card_row(index)

    return CONTENT_X + 26, y


def panel_dashboard_shot():
    """Review frame: the collapsed dashboard with header, slider, tiles, media, notifications."""
    with started(*ALL_SERVICES) as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=6, sliders=1, header=True)
        open_dashboard(
            fixture,
            layout,
            layout.tile(0),
            layout.tile(3),
            layout.slider_icon(),
            layout.media_button("play"),
            layout.row_center("notifications"),
        )
        fixture.shot("dashboard-collapsed")


def wifi_layout(entry=False, **rows):
    height = card_height(rows=WIFI_ROWS, entry=entry)

    return Dashboard(HEIGHT, card=("tile", 0), card_height=height, **rows)


def panel_detail_shot():
    """Review frames: Wi-Fi with the password field, Bluetooth and notifications cards."""
    with started(*ALL_SERVICES) as fixture:
        fixture.event(rb"^notify sent")
        closed = Dashboard(HEIGHT, toggles=6, sliders=1, header=True)
        open_dashboard(fixture, closed, closed.tile(0), closed.row_center("notifications"))

        rows = {"toggles": 6, "sliders": 1, "header": True}
        fixture.pointer.click(closed.tile_chevron(0))
        fixture.key("Down", "Down", "Return", *"secret")
        # The password field opens under Neighbor (row 2); its bottom border shows.
        x, y, width, _ = wifi_layout(entry=True, **rows).card_rect()
        border = (x + width - 60, y + 56 + 3 * 36 + 35)
        fixture.until(lambda frame: len(fixture.region(frame, border, half=2)) > 1)
        fixture.shot("wifi-expanded")

        changed(fixture, closed.tile(0), lambda: fixture.key("Escape", "Escape"))
        bluetooth = Dashboard(HEIGHT, card=("tile", 2), card_height=card_height(rows=5), **rows)
        click = closed.tile_chevron(3)
        changed(fixture, row_icon(bluetooth, 0), lambda: fixture.pointer.click(click))
        fixture.shot("bluetooth-expanded")

        changed(fixture, closed.tile(0), lambda: fixture.pointer.click(bluetooth.tile_chevron(3)))
        notes = Dashboard(HEIGHT, card="notifications", card_height=card_height(rows=6), **rows)
        click = closed.row_center("notifications")
        changed(fixture, row_icon(notes, 0), lambda: fixture.pointer.click(click))
        fixture.shot("notifications-expanded")


def panel_sound_card():
    """The volume chevron opens Sound under the slider: outputs, then one slider per
    application; a click on an application track sets that stream's volume."""
    streams = sink_input(5, b"Music", 32768) + sink_input(6, b"Browser", 65536)

    with started("power", audio=streams) as fixture:
        rows = {"toggles": 2, "sliders": 2, "volume": True, "header": True, "media": False}
        closed = Dashboard(HEIGHT, **rows)
        open_dashboard(fixture, closed, closed.slider_icon(0), closed.slider_icon(1))
        height = card_height(rows=1, sections=1, levels=2)
        sound = Dashboard(HEIGHT, card=("slider", 0), card_height=height, **rows)
        chevron = closed.slider_chevron(0)
        changed(fixture, row_icon(sound, 0), lambda: fixture.pointer.click(chevron))
        fixture.shot("sound-expanded")

        _, music = sound.card_row(2, [CARD_ROW, CARD_SECTION, CARD_LEVEL, CARD_LEVEL])
        fixture.pointer.click((CONTENT_X + 6 + 130 + 65, music))
        fixture.pulse.request(SET_STREAM_VOLUME)

        # The mute button sits at the right end of the row.
        x, _, width, _ = sound.card_rect()
        mute = (x + width - 28, music)
        fixture.pointer.click(mute)
        fixture.pulse.request(SET_STREAM_MUTE)

        # Streams that end leave the card: Applications section and rows go.
        gone = sound.card_row(2, [CARD_ROW, CARD_SECTION, CARD_LEVEL, CARD_LEVEL])
        changed(fixture, gone, lambda: fixture.pulse.set_streams(b""))


def open_wifi_detail(fixture):
    """Dashboard with the Wi-Fi card open: Home, Guest, Neighbor."""
    closed = Dashboard(HEIGHT, toggles=5, sliders=1, media=False)
    open_dashboard(fixture, closed, closed.tile(0), closed.tile(1))
    layout = wifi_layout(toggles=5, sliders=1, media=False)
    fixture.pointer.click(closed.tile_chevron(0))
    fixture.until(lambda frame: fixture.has_icon(frame, row_icon(layout, WIFI_ROWS - 1)))


def panel_wifi_connect_open():
    """Enter on an open network connects without a password."""
    with started("nm") as fixture:
        open_wifi_detail(fixture)
        fixture.key("Down", "Return")
        fixture.event(rb"^nm connect Guest open")


def panel_wifi_password():
    """A secured unsaved network asks for its password inline; Enter connects with it."""
    with started("nm") as fixture:
        open_wifi_detail(fixture)
        fixture.key("Up", "Up", "Down", "Down", "Return")
        fixture.key(*"hunterpw", "Return")
        fixture.event(rb"^nm connect Neighbor psk=hunterpw")


def panel_clear_all():
    """Mark read closes one notification, Clear all the rest; each sends NotificationClosed."""
    with started("notify") as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=2, sliders=1, media=False)
        open_dashboard(fixture, layout, layout.row_center("notifications"))
        fixture.pointer.click(layout.row_center("notifications"))
        notes = Dashboard(
            HEIGHT,
            toggles=2,
            sliders=1,
            media=False,
            card="notifications",
            card_height=card_height(rows=6),
        )
        fixture.until(lambda frame: fixture.has_icon(frame, row_icon(notes, 0)))

        # Clear all is the last selectable row; Down stops there.
        fixture.key(*["Down"] * 20, "Return")

        for _ in range(3):
            fixture.event(rb"^notify closed \d+ reason=2")


def panel_dashboard_media():
    """The media card buttons send Previous, PlayPause and Next to the player."""
    with started("mpris") as fixture:
        layout = Dashboard(HEIGHT, toggles=2, sliders=1)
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


def panel_media_title_pages():
    """The rail opens a long title and arrow keys page through it."""
    with started("mpris") as fixture:
        media = level_center(HEIGHT, 0)
        fixture.rail_ready(media)
        fixture.pointer.click(media)
        fixture.panel.wait(rb"^popup-frame-ready$")
        first = fixture.frame()
        fixture.key("Down")
        fixture.panel.wait(rb"^popup-frame-ready$")
        second = fixture.frame()

        def title(frame):
            return frame[3 * fixture.width * (media[1] - 33) : 3 * fixture.width * (media[1] + 20)]

        assert title(first) != title(second)

        player = DBusAddress(
            "/org/mpris/MediaPlayer2",
            bus_name="org.mpris.MediaPlayer2.PanelFixture",
            interface="org.mpris.MediaPlayer2.Player",
        )

        with open_dbus_connection(fixture.current.env["DBUS_SESSION_BUS_ADDRESS"]) as connection:
            connection.send_and_get_reply(new_method_call(player, "Next"))
            fixture.panel.wait(rb"^popup-frame-ready$")
            changed = fixture.frame()
            fixture.key("Down")
            fixture.panel.wait(rb"^popup-frame-ready$")
            changed_second = fixture.frame()
            assert title(changed) != title(changed_second)

            connection.send_and_get_reply(new_method_call(player, "Previous"))
            fixture.panel.wait(rb"^popup-frame-ready$")
            assert title(first) == title(fixture.frame())

        fixture.key("Down")
        fixture.panel.wait(rb"^popup-frame-ready$")
        fixture.key("Up")
        fixture.panel.wait(rb"^popup-frame-ready$")
        assert title(first) == title(fixture.frame())
        fixture.key("Escape")
        fixture.panel.wait(rb"xdg_popup@\d+\.destroy\(")


def panel_notification_reply():
    """An inline reply sends only the edited text and the selected notification ID."""
    with started("notify", size=f"416x{HEIGHT}", debug=False) as fixture:
        fixture.event(rb"^notify sent")
        layout = Dashboard(HEIGHT, toggles=2, sliders=1, media=False)
        row = layout.row_center("notifications")
        open_dashboard(fixture, layout, row)
        fixture.pointer.click(row)
        notes = Dashboard(
            HEIGHT,
            toggles=2,
            sliders=1,
            media=False,
            card="notifications",
            card_height=card_height(rows=6),
        )
        fixture.until(lambda frame: fixture.has_icon(frame, row_icon(notes, 0)))
        # Tab selects Backup's Mark read. Updates' Open and Reply come next.
        fixture.key("Tab", "Down", "Down", "Return", *"yesx", "BackSpace", "Return")
        fixture.event(rb"^notify reply 2 yes$")


def panel_dashboard_tiles():
    """Tile switch parts toggle Wi-Fi, Bluetooth and Do not disturb; VPN brings its
    profile up."""
    with started("nm", "bluez") as fixture:
        layout = Dashboard(HEIGHT, toggles=6, sliders=1, media=False)
        wifi, vpn, bluetooth, dnd = (layout.tile(rank) for rank in (0, 2, 3, 4))
        open_dashboard(fixture, layout, wifi, bluetooth)

        changed(fixture, wifi, lambda: fixture.pointer.click(wifi))
        fixture.event(rb"^nm wifi off")
        changed(fixture, bluetooth, lambda: fixture.pointer.click(bluetooth))
        fixture.event(rb"^bluez power off")
        changed(fixture, dnd, lambda: fixture.pointer.click(dnd))
        fixture.pointer.click(vpn)
        fixture.event(rb"^nm vpn up")

        ethernet = layout.tile(1)
        changed(fixture, ethernet, lambda: fixture.pointer.click(ethernet))
        fixture.event(rb"^nm ethernet down")
        changed(fixture, ethernet, lambda: fixture.pointer.click(ethernet))
        fixture.event(rb"^nm ethernet up")


def panel_ethernet_collapse():
    """The bottom-anchored dashboard shrinks monotonically as Ethernet folds."""
    with started(
        "nm", size="432x648", extra_env={"WM_TEST_ANIMATIONS": "on", "WM_TEST_TIME_SCALE": "2"}
    ) as fixture:
        height = 648
        actions = fixture.panel.wait(rb"\.session_actions, \([01], [01]\)")
        header = not actions.rstrip().endswith(b"(0, 0)")
        layout = Dashboard(height, toggles=5, sliders=1, media=False, header=header)
        fixture.rail_ready(chevron_center(height))
        fixture.key("Super+s")

        def edge():
            # The frame callback reports the edge after its surface commit is shown.
            return int(fixture.panel.wait(rb"^drawer-glass ").split()[1]) + 8

        collapsed = layout.top

        while edge() != collapsed:
            pass

        # Ethernet has seven rows, of which the card displays six at a time.
        expanded = collapsed - card_height(rows=6) - 8
        fixture.pointer.click(layout.tile_chevron(1))

        while edge() != expanded:
            pass

        lowest = expanded

        x, y = layout.tile_chevron(1)
        fixture.pointer.click((x, y + expanded - collapsed))

        while lowest != collapsed:
            current = edge()
            assert lowest <= current <= collapsed, (lowest, current, collapsed)
            lowest = current


def panel_dashboard_slider():
    """Dragging the brightness track sets the level live; the wheel moves it by 5 %."""
    with started("power") as fixture:
        layout = Dashboard(HEIGHT, toggles=2, sliders=1, media=False, header=True)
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


def panel_dashboard_color():
    """Without a backlight, the slider sets output light and the tile switches night light."""
    config = "output {\n night-temperature = 3400\n night-from = 19:00\n night-to = 07:00\n}\n"

    # Noon UTC is outside the configured schedule. The tile still shows Scheduled.
    env = {"TZ": "UTC", "WM_TEST_CLOCK": "43200"}

    with started("notify", size="448x360", config=config, extra_env=env) as fixture:
        fixture.event(rb"^notify sent")
        fixture.panel.wait(rb"wm_panel_v1.*night_light_schedule, \(1\)")
        layout = Dashboard(360, toggles=2, sliders=1, media=False)
        night = layout.tile(1)
        x, y, _, height = layout.tile_rect(1)
        fixture.rail_ready(chevron_center(360), level_center(360, 0))
        fixture.key("Super+s")
        fixture.until(lambda shot: fixture.has_icon(shot, (x + 23, y + height // 2)))
        fixture.pointer.click(layout.track(fraction=0.5))
        report = fixture.panel.wait(rb"wm_panel_v1.*\.brightness, \([1-9][0-9]\)")
        percent = int(report.rsplit(b"(", 1)[1].split(b")")[0])
        assert 40 <= percent <= 50, percent

        fixture.pointer.click(night)
        fixture.panel.wait(rb"wm_panel_v1.*\.night_light, \(0, 0\)")
        fixture.panel.wait(rb"wm_panel_v1.*night_light_schedule, \(0\)")
        fixture.pointer.click(night)
        fixture.panel.wait(rb"wm_panel_v1.*\.night_light, \(1, 3400\)")
        events = fixture.current.finish()
        assert ["panel-brightness", str(percent)] in events, events
