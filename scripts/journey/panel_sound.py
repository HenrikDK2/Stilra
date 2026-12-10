"""Exercise Sound controls and native overflow name tips."""

import time

from captures import capture
from files_cases import click
from shell_cases import changed
from visuals import deadline

WALLPAPER = (34, 96, 142)


def check_name_tip(desktop, bubble, point, away, keys):
    baseline = desktop.until_frame(lambda _: True).crop(*bubble)

    def move(coordinates):
        x, y = coordinates
        desktop.pointer(f"move {x} {y}")

    with deadline("the truncated label did not show a tooltip"):
        tooltip = desktop.until_frame(
            lambda frame: frame.crop(*bubble).max_difference(baseline) > 50,
            trigger=lambda: move(point),
        ).crop(*bubble)

    with deadline("the tooltip stayed open outside its label"):
        desktop.until_frame(
            lambda frame: frame.crop(*bubble).max_difference(baseline) < 12,
            trigger=lambda: move(away),
        )

    with deadline("the focused label did not show the same tooltip"):
        desktop.until_frame(
            lambda frame: frame.crop(*bubble).max_difference(tooltip) < 12,
            trigger=lambda: desktop.key(*keys),
        )


def check_track_title(desktop, label, previous, name):
    changed(desktop, label, previous)

    if name and name != "Third Song":
        return

    bubble = (104, 846, 322, 68)
    baseline = desktop.until_frame(lambda _: True)
    title = baseline.crop(*label)

    with deadline("the Media title did not respond to hover"):
        hovered = desktop.until_frame(
            lambda frame: frame.crop(*label).max_difference(title) > 8,
            trigger=lambda: desktop.pointer("move 185 944"),
        )

    assert hovered.crop(*bubble).max_difference(baseline.crop(*bubble)) < 12

    with deadline("the Media title did not clear hover"):
        desktop.until_frame(
            lambda frame: frame.crop(*label).max_difference(title) < 6,
            trigger=lambda: desktop.pointer("move 78 944"),
        )


def sound_controls(desktop):
    desktop.step("the Sound icon opens the full Devices menu directly")
    above_label = (150, 787, 310, 31)
    edge = (470, 988)
    input_track = (250, 1024, 190, 32)
    input_name = (146, 1024, 96, 32)
    outputs = (110, 800, 400, 200)
    accent = bytes((245, 165, 36)) * 6

    # No compact slider row: the tall Devices card covers the edge pixel at once.
    with deadline("the Sound icon did not open the Devices tab"):
        capture(desktop.until_frame(lambda frame: frame.pixel(*edge) != WALLPAPER), "sound-open")

    desktop.step("select the microphone below four outputs and see its active level")

    with deadline("the microphone row below four outputs was not selectable"):
        click(desktop, 186, 1040)
        next(row for row in desktop.audio if row == b"default source mic\n")

    with deadline("the selected microphone did not show an active slider"):
        selected = desktop.until_frame(lambda frame: accent in frame.crop(*input_track).data)
        first_input = selected.crop(*input_name)

    desktop.pointer("move 470 735")
    devices = desktop.until_frame(lambda _: True)
    previous = devices.crop(*above_label)

    with deadline("the truncated output name did not show a tooltip above its label"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) > 40,
            trigger=lambda: desktop.pointer("move 186 842"),
        )

    with deadline("the tooltip stayed open over a short name"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) < 10,
            trigger=lambda: desktop.pointer("move 186 884"),
        )

    with deadline("Sound did not switch to Applications or control the playback stream"):
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == WALLPAPER,
            trigger=lambda: desktop.key("Right"),
        )
        click(desktop, 415, 824)
        next(row for row in desktop.audio if row.startswith(b"playback volume "))
        desktop.key("Tab", "Return")
        next(row for row in desktop.audio if row == b"playback muted 1\n")

    with deadline("Sound did not return to Devices"):
        click(desktop, 170, 776)
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == devices.pixel(*edge),
        )

    desktop.pointer("move 77 776")

    with deadline("the focused output name did not show its tooltip"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) > 40,
            trigger=lambda: desktop.key("Tab"),
        )

    # Shift+Right used to collapse to the compact row; the full card now stays.
    desktop.key("Shift+Right")
    time.sleep(0.4)
    assert desktop.until_frame(lambda _: True).pixel(*edge) != WALLPAPER, "Sound collapsed"

    desktop.step("navigate past the first microphone and select the next input by keyboard")

    # Reopen from the icon for a fresh card focus, as the old collapse and expand did.
    from panel_sections import open_tray_section

    with deadline("Escape did not close Sound"):
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == WALLPAPER,
            trigger=lambda: desktop.key("Escape"),
        )

    with deadline("Sound did not reopen Devices"):
        open_tray_section(desktop, 22, 168)
        desktop.until_frame(lambda frame: frame.pixel(*edge) != WALLPAPER)

    with deadline("the second microphone was unreachable in the longer list"):
        desktop.key("Tab", "Down", "Down", "Down", "Down", "Down", "Return")
        next(row for row in desktop.audio if row == b"default source usb-mic\n")

    with deadline("the default microphone did not lead the Input list with its level"):
        shown = desktop.until_frame(
            lambda frame: (
                frame.crop(*input_name).max_difference(first_input) > 40
                and accent in frame.crop(*input_track).data
            ),
        ).crop(*outputs)

    with deadline("wheel over the default microphone slider did not scroll the list"):
        desktop.until_frame(
            lambda frame: frame.crop(*outputs).max_difference(shown) > 40,
            trigger=lambda: desktop.pointer("move 186 1040", "scroll down"),
        )

    scrolled = desktop.until_frame(lambda _: True).crop(*outputs)

    # The wheel belongs to the list under the pointer: outside the card nothing scrolls.
    desktop.pointer("move 900 600", "scroll up")
    time.sleep(0.4)
    assert desktop.until_frame(lambda _: True).crop(*outputs).max_difference(scrolled) < 12

    # Anywhere inside the card scrolls it, over a heading as well as over a slider.
    with deadline("wheel over the list heading did not scroll the list"):
        desktop.until_frame(
            lambda frame: frame.crop(*outputs).max_difference(scrolled) > 40,
            trigger=lambda: desktop.pointer("move 186 812", "scroll up"),
        )

    desktop.step("scroll the list to the top, then one stroke down moves it at once")
    desktop.pointer("move 186 812", *["scroll up"] * 8)
    time.sleep(0.4)
    top = desktop.until_frame(lambda _: True).crop(*outputs)

    with deadline("the first wheel stroke at the top did not move the list"):
        desktop.pointer("move 186 812", "scroll down")
        desktop.until_frame(lambda frame: frame.crop(*outputs).max_difference(top) > 40)
