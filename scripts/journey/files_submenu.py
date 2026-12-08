"""Verify Files submenus open on hover, tolerate aimed pointer paths and follow the keyboard."""

from files_drag_trash import click
from files_views import CARD, details_selection
from visuals import deadline


def inspect_submenu_hover(desktop, row, trace):
    desktop.step("hover Open With with no click, aim across rows, switch rows and use keys")
    x, y = row
    rect = (x, y, 560, 370)
    desktop.pointer("move 120 380")
    baseline = desktop.until_frame(details_selection).crop(*rect)
    click(desktop, x, y, "right")
    # The default lookup precedes this menu's ready line, past the Open With chooser's.
    trace(b"files-menu-default app=journey-open")
    line = trace(b"files-menu-ready", b"child=false")
    width = round(int(line.split(b"width=")[1].split()[0]) * 1.15)
    # Hover only after the menu is visible, so the pointer enters a mapped popup.
    desktop.region(rect, lambda area: area.pixel(22, 55) == CARD)
    closed = baseline.pixel(width + 9, 74)

    def opened(area):
        return area.pixel(width + 9, 74) == CARD

    def shut(area):
        return area.pixel(width + 9, 74) == closed

    open_with = (x + 80, y + 60)

    with deadline("Hovering Open With did not open its submenu"):
        desktop.pointer(f"move {open_with[0]} {open_with[1]}")
        trace(b"files-submenu-hover")
        trace(b"files-menu-ready", b"child=true")
        area = desktop.region(rect, opened)

    # The pointer is still in the parent, so the keyboard stays there too.
    assert area.pixel(width + 40, 74) == CARD

    with deadline("Escape did not close only the hover-opened submenu"):
        desktop.key("Escape")
        trace(b"files-submenu-close")
        area = desktop.region(rect, shut)

    # The parent stays open with the pointer's row still highlighted.
    assert area.pixel(40, 120) == CARD, area.pixel(40, 120)
    assert area.pixel(22, 55) != CARD, area.pixel(22, 55)

    with deadline("Moving within the row did not reopen the submenu"):
        desktop.pointer(f"move {open_with[0] + 2} {open_with[1]}")
        trace(b"files-submenu-hover")
        trace(b"files-menu-ready", b"child=true")
        desktop.region(rect, opened)

    # Aim diagonally at the submenu across the row below without closing it.
    target = (x + width + 40, y + 100)
    steps = 8

    with deadline("The submenu did not survive an aimed pointer path"):
        for step in range(1, steps + 1):
            px = open_with[0] + (target[0] - open_with[0]) * step // steps
            py = open_with[1] + (target[1] - open_with[1]) * step // steps
            desktop.pointer(f"move {px} {py}")

        line = trace(b"files-submenu-")
        assert b"files-submenu-enter" in line, line
        desktop.region(rect, opened)

    with deadline("Left did not close the submenu"):
        desktop.key("Left")
        trace(b"files-submenu-close")
        desktop.region(rect, shut)

    with deadline("Hovering Open With again did not open its submenu"):
        desktop.pointer(f"move {open_with[0]} {open_with[1]}")
        trace(b"files-submenu-hover")
        desktop.region(rect, opened)

    with deadline("Hovering another row did not close the submenu"):
        desktop.pointer(f"move {open_with[0]} {y + 110}")
        trace(b"files-submenu-close")
        desktop.region(rect, shut)

    with deadline("Right did not open the submenu with its first row focused"):
        desktop.key("Down", "Right")
        trace(b"files-menu-ready", b"child=true")
        area = desktop.region(rect, opened)
        desktop.until_frame(lambda frame: frame.crop(*rect).pixel(width + 40, 74) != CARD)

    with deadline("Left did not close the keyboard-opened submenu"):
        desktop.key("Left")
        trace(b"files-submenu-close")
        desktop.region(rect, shut)

    desktop.key("Escape")
    desktop.pointer("move 120 380")
    desktop.region(rect, lambda area: area.pixel(22, 55) == baseline.pixel(22, 55))
