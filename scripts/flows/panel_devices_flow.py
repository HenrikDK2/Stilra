"""Pair Bluetooth devices and change microphone and slider settings in a private panel."""

import struct

from panel_audio_fixture import (
    SET_DEFAULT_SOURCE,
    SET_SOURCE_MUTE,
    SET_SOURCE_VOLUME,
    number,
    source,
    string,
)
from panel_dashboard_flow import changed, open_dashboard
from panel_dashboard_geometry import CARD_LEVEL, CARD_ROW, CARD_SECTION, Dashboard, card_height
from panel_fixture import HEIGHT, started
from panel_geometry import network_center


def open_bluetooth(fixture):
    rail = network_center(HEIGHT, 1, 0)
    fixture.rail_ready(rail)
    fixture.pointer.click(rail)
    options = dict(sliders=1, toggles=3, media=False, card=("tile", 0))
    closed_scan = Dashboard(HEIGHT, card_height=card_height(rows=5), **options)
    discover = closed_scan.card_row(0)
    fixture.until(lambda frame: fixture.has_icon(frame, (120, discover[1])))
    fixture.pointer.click(discover)
    fixture.event(rb"^bluez discovery on")
    scanning = Dashboard(HEIGHT, card_height=card_height(rows=6), **options)
    last_row = scanning.card_row(5)
    fixture.until(lambda frame: fixture.has_icon(frame, (120, last_row[1])))

    return options


def pair(fixture, options, name, row):
    fixture.key(*(["Tab"] * (row + 1)), "Return")
    fixture.event(rb"^bluez pair " + name)

    # The prompt adds a visible field after four rows in the scroll window.
    prompt = Dashboard(HEIGHT, card_height=card_height(rows=4, entry=True), **options)
    x, y, width, height = prompt.card_rect()
    button = (x + width - 35, y + height - 27)
    fixture.until(lambda frame: fixture.has_icon(frame, button))


def panel_bluetooth_confirm():
    with started("bluez") as fixture:
        options = open_bluetooth(fixture)
        pair(fixture, options, b"Speaker", 6)
        fixture.key("Return")
        fixture.event(rb"^bluez confirmed")


def panel_bluetooth_pin():
    with started("bluez") as fixture:
        options = open_bluetooth(fixture)
        pair(fixture, options, b"Numpad", 5)
        fixture.key("4", "2", "Return")
        fixture.event(rb"^bluez pin 42")


def panel_bluetooth_devices():
    with started("bluez") as fixture:
        options = open_bluetooth(fixture)
        card = Dashboard(HEIGHT, card_height=card_height(rows=6), **options)
        headset, trust, keyboard = (card.card_row(index) for index in (1, 2, 3))
        fixture.pointer.click(headset)
        fixture.event(rb"^bluez disconnect Headset")
        fixture.pointer.click(trust)
        fixture.event(rb"^bluez trusted Headset true")
        fixture.pointer.click(keyboard)
        fixture.event(rb"^bluez connect Keyboard")
        fixture.pointer.click(card.card_row(0))
        fixture.event(rb"^bluez discovery off")


def panel_sound_inputs():
    microphone = source(5, b"internal", b"Built-in microphone", 32768)
    headset = source(6, b"headset", b"Headset microphone", 65536)

    with started(audio=b"") as fixture:
        fixture.pulse.update_source(b"internal")
        fixture.pulse.update_inputs(microphone + headset)
        rows = dict(sliders=2, toggles=2, volume=True, media=False)
        closed = Dashboard(HEIGHT, **rows)
        open_dashboard(fixture, closed, closed.slider_icon())
        heights = [CARD_ROW, CARD_SECTION, CARD_ROW, CARD_ROW, CARD_LEVEL]
        card = Dashboard(HEIGHT, card=("slider", 0), card_height=64 + sum(heights), **rows)
        _, y, _, _ = card.card_rect()
        changed(fixture, (123, y + 28), lambda: fixture.pointer.click(closed.slider_chevron()))
        fixture.pointer.click(card.card_row(3, heights))
        _, args = fixture.pulse.read_request(SET_DEFAULT_SOURCE)
        assert args == string(b"headset")

        _, source_y = card.card_row(3, heights)
        changed(fixture, (374, source_y), lambda: fixture.pulse.update_source(b"headset"))
        fixture.key("Tab", "Tab", "Tab", "Tab", "Page-Down")
        _, args = fixture.pulse.read_request(SET_SOURCE_VOLUME)
        assert args.startswith(number(6) + b"Nv\x02")
        assert struct.unpack_from(">II", args, 8) == (58983, 58983)
        fixture.key("space")
        _, args = fixture.pulse.read_request(SET_SOURCE_MUTE)
        assert args == number(6) + b"N1"


def panel_slider_keys():
    with started("power", audio=b"") as fixture:
        closed = Dashboard(HEIGHT, sliders=2, toggles=2, volume=True, header=True, media=False)
        open_dashboard(fixture, closed, closed.slider_icon(1))
        x, y = closed.track(1)
        before = fixture.region(fixture.frame(), (x, y), half=13)
        fixture.key("Tab", "Tab")
        fixture.until(lambda frame: fixture.region(frame, (x, y), half=13) != before)

        for key, percent in [("Right", 55), ("Page-Up", 65), ("End", 100), ("Home", 0)]:
            fixture.key(key)
            assert fixture.event(rb"^brightness ") == f"brightness {percent}\n".encode()
            expected_x, _ = closed.track(1, percent / 100)
            fixture.until(lambda frame: abs(closed.knob_x(fixture, frame, 1) - expected_x) <= 2)
