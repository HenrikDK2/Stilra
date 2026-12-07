"""Exercise Sound controls and native overflow name tips."""

from files_cases import click
from shell_cases import changed
from visuals import deadline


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
    desktop.step("expand Sound by keyboard and reveal the full output name on hover")
    above_label = (150, 902, 310, 31)
    primary = (106, 867, 400, 55)
    edge = (470, 988)
    compact = desktop.until_frame(lambda _: True)

    with deadline("Sound did not open the expanded Devices tab"):
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) != compact.pixel(*edge),
            trigger=lambda: desktop.key("Shift+Right"),
        )

    desktop.pointer("move 470 840")
    devices = desktop.until_frame(lambda _: True)
    previous = devices.crop(*above_label)

    with deadline("the truncated output name did not show a tooltip above its label"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) > 40,
            trigger=lambda: desktop.pointer("move 186 956"),
        )

    with deadline("the tooltip stayed open over a short name"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) < 10,
            trigger=lambda: desktop.pointer("move 186 1010"),
        )

    with deadline("Sound did not switch to Applications or control the playback stream"):
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == compact.pixel(*edge),
            trigger=lambda: desktop.key("Right"),
        )
        click(desktop, 415, 940)
        next(row for row in desktop.audio if row.startswith(b"playback volume "))
        desktop.key("Tab", "Return")
        next(row for row in desktop.audio if row == b"playback muted 1\n")

    with deadline("Sound did not return to Devices"):
        click(desktop, 170, 886)
        desktop.until_frame(
            lambda frame: frame.pixel(*edge) == devices.pixel(*edge),
        )

    desktop.pointer("move 77 900")

    with deadline("the focused output name did not show its tooltip"):
        desktop.until_frame(
            lambda frame: frame.crop(*above_label).max_difference(previous) > 40,
            trigger=lambda: desktop.key("Tab"),
        )

    with deadline("Sound did not return to the compact output row"):
        desktop.until_frame(
            lambda frame: frame.crop(*primary).max_difference(compact.crop(*primary)) < 12,
            trigger=lambda: click(desktop, 525, 885),
        )
