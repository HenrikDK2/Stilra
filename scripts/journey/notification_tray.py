"""Verify notification history entry cards: image, full body, action buttons and header."""

from contextlib import closing
from pathlib import Path

from jeepney import DBusAddress, new_method_call
from jeepney.io.blocking import open_dbus_connection
from panel_sections import PANEL_SCALE, open_tray_section, status_point
from sharing import Bus
from visuals import deadline

NAME = "org.freedesktop.Notifications"
PUBLIC = DBusAddress("/org/freedesktop/Notifications", NAME, NAME)
HISTORY_NAME = "org.stilra.Notifications"
HISTORY = DBusAddress("/org/stilra/Notifications", HISTORY_NAME, HISTORY_NAME)
MAGENTA = (255, 0, 255)
BODY = ("First body line", "Second body line", "Third body line")

# Logical geometry of the card (packages/panel/panel/src/dashboard/drawer/card*.rs and
# details/notices.rs): header height, card insets, entry head, body line and button line.
HEADER, INSET, CONTENT = 56, 16, 304
HEAD, LINE, ACTIONS, PAD, TEXT = 54, 18, 42, 12, 64
IMAGE, IMAGE_INSET, IMAGE_TOP = 40, 12, 14


def px(length):
    return round(length * PANEL_SCALE)


def notify_with_image(bus):
    size = 48
    pixels = bytes(MAGENTA + (255,)) * (size * size)
    image = ("(iiibiiay)", (size, size, size * 4, True, 8, 4, pixels))
    message = new_method_call(
        PUBLIC,
        "Notify",
        "susssasa{sv}i",
        (
            "Journey",
            0,
            "",
            "Pictured message",
            "\n".join(BODY),
            ["default", "Open", "later", "Later"],
            {"image-data": image},
            0,
        ),
    )

    return bus.send_and_get_reply(message).body[0]


def save(desktop, frame):
    path = Path("/workspace/.target")

    if path.is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        (path / f"notification-tray-{renderer}.ppm").write_bytes(frame.ppm())


def close(color, expected, tolerance=8):
    return max(abs(a - b) for a, b in zip(color, expected)) <= tolerance


def distance(color, other):
    return max(abs(a - b) for a, b in zip(color, other))


def find_image(frame):
    """Top-left corner of the magenta entry image inside the history popover."""
    _, anchor = status_point(50, 140)

    for y in range(max(0, anchor - px(400)), frame.height):
        for x in range(px(76), px(76 + CONTENT + 40)):
            if close(frame.pixel(x, y), MAGENTA):
                # The first hit lies on the rounded top edge; the middle row starts at the
                # image's left edge.
                middle = y + px(IMAGE // 2)
                left = next(
                    x for x in range(px(76), x + 1) if close(frame.pixel(x, middle), MAGENTA)
                )
                return left, y

    raise AssertionError("the history entry shows no image")


def rightmost(frame, y, start, end, background):
    """Last x in `start..end` on row `y` that differs from `background`."""
    return max(
        x
        for x in range(start, end)
        if max(abs(a - b) for a, b in zip(frame.pixel(x, y), background)) > 2
    )


def entry_card(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        desktop.step("show image, full body and action buttons in a history entry card")
        item = notify_with_image(bus)

        with deadline("notification history did not open"):
            frame = open_tray_section(desktop, 50, 140)

        save(desktop, frame)
        image_x, image_y = find_image(frame)
        entry_x, entry_y = image_x - px(IMAGE_INSET), image_y - px(IMAGE_TOP)
        height = HEAD + LINE * len(BODY) + ACTIONS + PAD
        center = (image_x + px(IMAGE // 2), image_y + px(IMAGE // 2))
        assert close(frame.pixel(*center), MAGENTA), f"image center is {frame.pixel(*center)}"

        card = frame.pixel(entry_x + px(6), entry_y + px(30))
        popover = frame.pixel(entry_x - px(6), entry_y + px(30))
        assert not close(card, popover, 2), "entry card has no fill of its own"

        for index, line in enumerate(BODY):
            line_y = entry_y + px(HEAD + LINE * index)
            assert line_y + px(LINE) <= frame.height, f"body line {index + 1} is off screen"
            band = frame.crop(entry_x + px(TEXT), line_y, px(120), px(LINE))
            assert any(
                not close(band.pixel(x, y), card, 60)
                for x in range(band.width)
                for y in range(band.height)
            ), f"body line {index + 1} ({line!r}) is not painted"

        bottom = entry_y + px(height - 4)
        edge = frame.pixel(entry_x + px(6), bottom)
        assert distance(edge, card) < distance(edge, popover), f"entry card ends early: {edge}"
        button_y = entry_y + px(HEAD + LINE * len(BODY) + ACTIONS // 2)
        button = frame.pixel(entry_x + px(TEXT + 3), button_y)
        assert not close(button, card, 2), "action button has no shared button fill"

        desktop.step("align the Do not disturb switch with the entry card's right edge")
        # Stop halfway into the inset so the popover's own border is not counted.
        end = entry_x + px(CONTENT - 2 * INSET + INSET // 2)
        card_right = rightmost(frame, entry_y + px(30), entry_x, end, popover)
        switch_y = entry_y - px(HEADER - 12 - 16)
        switch_right = rightmost(frame, switch_y, entry_x + px(CONTENT // 2), end, popover)
        assert abs(card_right - switch_right) <= 1, (
            f"switch ends at {switch_right}, entry card at {card_right}"
        )

        bus.send_and_get_reply(new_method_call(HISTORY, "Dismiss", "u", (item,)))
        desktop.key("Escape")
