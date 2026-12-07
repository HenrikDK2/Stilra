"""Check independent Quick Settings sections through real rail input."""

from files_cases import click
from sharing_picker import click as click_logical
from visuals import deadline


DRAWER = (96, 530, 365, 550)
WALLPAPER = (34, 96, 142)
PANEL_SCALE = 1.15


def open_drawer(desktop):
    x, y = map(desktop.shot.px, (41, 985)) if desktop.shot else (41, 985)
    click(desktop, x, y)


def click_status(desktop, x, from_bottom):
    click_logical(desktop, x, 1080 / PANEL_SCALE - from_bottom)


def open_tray_section(desktop, x, from_bottom, min_height, max_height):
    # Sample the original glass in its left padding. Its top must lie between
    # the two probes, with room for a detail card but no other dashboard rows.
    column = 94
    inside = 1080 - round(min_height * PANEL_SCALE)
    outside = 1080 - round(max_height * PANEL_SCALE)

    return desktop.until_frame(
        lambda shot: (
            shot.pixel(column, inside) != WALLPAPER and shot.pixel(column, outside) == WALLPAPER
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
        ("Wi-Fi", 22, 224, 155, 375),
        ("Ethernet", 50, 224, 155, 375),
        ("VPN", 22, 196, 155, 375),
        ("Bluetooth", 50, 196, 155, 375),
        ("Sound", 22, 168, 155, 375),
        ("Brightness", 50, 168, 52, 80),
        ("Notifications", 22, 140, 150, 375),
        ("Battery", 50, 140, 50, 67),
    )

    for name, x, from_bottom, min_height, max_height in sections:
        desktop.step(f"open only the {name} section from the rail")

        with deadline(f"the {name} rail button did not open only its section"):
            open_tray_section(desktop, x, from_bottom, min_height, max_height)

        dismiss_with_escape(desktop, closed, f"{name} section")

    desktop.step("switch between rail sections and dismiss by clicking the same button")
    open_tray_section(desktop, 50, 140, 50, 67)
    open_tray_section(desktop, 22, 168, 155, 375)
    click_status(desktop, 22, 168)
    desktop.golden(DRAWER, closed, tolerance=12)

    for entry, trigger in (
        ("rail chevron", lambda: open_drawer(desktop)),
        ("Super+S", lambda: desktop.key("Super+s")),
    ):
        desktop.step(f"open the full dashboard from a section with {entry}")
        open_tray_section(desktop, 50, 140, 50, 67)
        desktop.until_frame(lambda shot: shot.pixel(94, 640) != WALLPAPER, trigger=trigger)
        dismiss_with_escape(desktop, closed, f"dashboard opened with {entry}")
