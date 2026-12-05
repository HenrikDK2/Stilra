"""Rail right click toggles and wheel levels against the private service fixtures.

Each flow starts only the fixtures it needs, so the rail holds just those cells: the
network group counts from the bottom, then the level cells above the chevron.
"""

from panel_audio_fixture import SET_SINK_MUTE
from panel_fixture import HEIGHT, started
from panel_geometry import level_center, network_center


def toggle(fixture, cell, event):
    """Right click `cell`, wait for the service to see it and for the icon to change."""
    before = fixture.region(fixture.frame(), cell)
    fixture.pointer.click(cell, "right")
    fixture.event(event)
    fixture.until(lambda frame: fixture.region(frame, cell) != before)


def panel_right_click_network():
    """Right click toggles Wi-Fi and the first VPN profile."""
    with started("nm") as fixture:
        # Network group: VPN, Ethernet, Wi-Fi from the bottom; one level cell (notifications).
        vpn, wifi = network_center(HEIGHT, 1, 0), network_center(HEIGHT, 1, 2)
        fixture.rail_ready(vpn, wifi)

        toggle(fixture, wifi, rb"^nm wifi off")
        toggle(fixture, wifi, rb"^nm wifi on")
        toggle(fixture, vpn, rb"^nm vpn up")
        toggle(fixture, vpn, rb"^nm vpn down")


def panel_right_click_bluetooth():
    """Right click toggles the adapter power."""
    with started("bluez") as fixture:
        bluetooth = network_center(HEIGHT, 1, 0)
        fixture.rail_ready(bluetooth)

        toggle(fixture, bluetooth, rb"^bluez power off")
        toggle(fixture, bluetooth, rb"^bluez power on")


def panel_right_click_dnd():
    """Right click on the bell toggles Do not disturb; the icon shows it."""
    with started() as fixture:
        bell = level_center(HEIGHT, 0)
        fixture.rail_ready(bell)
        before = fixture.region(fixture.frame(), bell)
        fixture.pointer.click(bell, "right")
        fixture.until(lambda frame: fixture.region(frame, bell) != before)


def panel_right_click_mute():
    """Right click on the speaker mutes the default output."""
    with started(audio=b"") as fixture:
        # Level cells from the chevron: notifications, volume.
        volume = level_center(HEIGHT, 1)
        fixture.rail_ready(volume)
        fixture.pointer.click(volume, "right")
        fixture.pulse.request(SET_SINK_MUTE)


def panel_scroll_brightness():
    """One wheel notch over the brightness icon moves the backlight by 5 %."""
    height = 480

    with started("power", size=f"320x{height}") as fixture:
        # Level cells from the chevron: battery, notifications, brightness.
        brightness = level_center(height, 2)
        ready = fixture.rail_ready(brightness)
        x, y = brightness
        # The rail has an 8 px margin. This point on the lower-left arc is
        # beyond 50 % clockwise from the top and within the filled 55 % arc.
        gauge_x, gauge_y = x + 8 - 3, y - 8 + 11

        def raised(frame):
            red, _, blue = fixture.pixel(frame, gauge_x, gauge_y)

            return red - blue > 75

        # The backlight starts at 50 %.
        assert not raised(ready)
        fixture.pointer.scroll(brightness, "up")
        assert fixture.event(rb"^brightness ") == b"brightness 55\n"
        # The service log precedes the D-Bus reply. Wait for the rail to show
        # the new value before scrolling again.
        fixture.until(raised)
        fixture.pointer.scroll(brightness, "down")
        assert fixture.event(rb"^brightness ") == b"brightness 50\n"
