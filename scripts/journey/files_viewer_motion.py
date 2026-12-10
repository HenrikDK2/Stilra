"""Verify the embedded Image Viewer slides in the direction of navigation."""

from files_drag_trash import click, open_path
from files_fixture import VIEWER_COLORS, fixture_png
from captures import capture
from visuals import deadline

# Frames are sparse when the machine is loaded: a quarter speed keeps the slide on screen for
# many of them, so the intermediate frames the checks look for always exist.
SLOW = "animations = on\nanimations {\n speed = 0.25\n}\n"
ABSENT = (1, 2, 3)
STAGE = (24, 24, 24)


def is_blend(pixel, color):
    """Whether `pixel` is `color` partly faded over the stage, the same fraction per channel."""
    steps = [(p - s) / (c - s) for p, s, c in zip(pixel, STAGE, color) if abs(c - s) > 40]

    return (
        bool(steps) and all(0.05 < step < 0.95 for step in steps) and max(steps) - min(steps) < 0.1
    )


def verify_slide(desktop, colors, stage, controls, show, trace, reconfigure=None):
    """Start on the first of four solid-color images; `stage` is the (left, right) pixel span."""
    left, right = stage
    next_image, previous_image = controls

    center = (left + right) // 2

    def mid_slide(frame, outgoing, incoming, rightward):
        # An image is off-center on the side it travels toward or from, and
        # nothing leaks over the card around the stage.
        mid = frame.height // 2
        row = frame.row(mid)
        outside = (frame.pixel(left - 4, mid), frame.pixel(right + 4, mid))

        if any(pixel in (tuple(outgoing), tuple(incoming)) for pixel in outside):
            return False

        incoming_x = row.find(bytes(incoming)) // 3 if bytes(incoming) in row else None
        outgoing_x = row.find(bytes(outgoing)) // 3 if bytes(outgoing) in row else None
        sign = 1 if rightward else -1

        return (incoming_x is not None and (incoming_x - center) * sign > 30) or (
            outgoing_x is not None and (outgoing_x - center) * sign < -30
        )

    def slide(outgoing, incoming, trigger, rightward):
        with deadline("Files viewer did not slide the images in the navigation direction"):
            desktop.until_frame(
                lambda frame: mid_slide(frame, outgoing, incoming, rightward),
                trigger=trigger,
            )

        show(incoming, None)

    desktop.step("slide the next image in from the right and the previous one in from the left")
    slide(colors[0], colors[1], next_image, True)
    slide(colors[1], colors[0], previous_image, False)

    desktop.step("reverse a slide mid-motion and settle on the original image")

    def reverse():
        next_image()
        previous_image()

    show(colors[0], reverse)

    desktop.step("slide from the last image to the first when Next wraps")

    for color in colors[1:]:
        show(color, next_image)

    slide(colors[3], colors[0], next_image, True)

    desktop.step("close and reopen the viewer; the opening image slides in from the right")
    # One image on an empty stage: no color leaves, so any outgoing one is absent.
    slide(ABSENT, colors[0], lambda: desktop.key("Escape", "Return"), True)

    if reconfigure is None:
        return

    log = []

    def opening(text):
        with deadline("Files viewer did not close"):
            desktop.until_frame(
                lambda frame: frame.pixel(center, frame.height // 2) != tuple(colors[0]),
                trigger=lambda: desktop.key("Escape"),
            )

        reconfigure(text)
        seen = []

        def settled(frame):
            mid = frame.height // 2
            moving = mid_slide(frame, ABSENT, colors[0], True)
            blended = is_blend(frame.pixel(center, mid), colors[0])
            seen.append((moving, blended))

            return frame.pixel(center, mid) == tuple(colors[0]) and not moving

        with deadline("Files viewer did not open with the configured transition"):
            desktop.until_frame(settled, trigger=lambda: desktop.key("Home", "Return"))

        assert not any(moving for moving, _ in seen), "viewer slid despite its setting"

        log.append(seen)

        return any(blended for _, blended in seen)

    desktop.step("restore a configured fade, then none, for the opening image")
    assert opening(SLOW + "image-viewer {\n transition = fade\n}\n"), f"fade did not blend: {log}"
    assert not opening(SLOW + "image-viewer {\n transition = none\n}\n"), "none still animated"
    reconfigure("")


def verify_image_viewer_wrap(desktop, listed, trace, reconfigure=None):
    folder = desktop.home / ".viewer-navigation"
    folder.mkdir()
    colors = VIEWER_COLORS
    # Journey configs disable animations; the viewer steps need them.
    reconfigure(SLOW)

    for index, color in enumerate(colors, start=1):
        (folder / f"{index}.png").write_bytes(fixture_png(color))

    def show(color, trigger, counter=None):
        with deadline(f"Files viewer did not show {color} with the expected counter"):
            return desktop.until_frame(
                lambda frame: (
                    frame.pixel(frame.width // 2, frame.height // 2) == color
                    and (counter is None or frame.crop(*count_area) == counter)
                ),
                trigger=trigger,
            )

    desktop.step("open the first of four images in Files")
    open_path(desktop, folder, listed)

    def centered(frame):
        # The opening image slides in; measure the stage once it has settled.
        row = frame.row(frame.height // 2)
        image = bytes(colors[0])
        stage = bytes((24, 24, 24))
        edges = (
            row.find(stage),
            row.find(image),
            row.rfind(image) + 3,
            row.rfind(stage) + 3,
        )

        return min(edges) >= 0 and abs((edges[1] - edges[0]) - (edges[3] - edges[2])) <= 9

    with deadline("Files viewer did not settle the opening image"):
        first = desktop.until_frame(centered, trigger=lambda: desktop.key("Home", "Return"))

    trace(b"files-viewer-image-ready")
    stage_color = (24, 24, 24)
    band = bytes(stage_color) * 60
    row = first.row(first.height // 2)
    left = row.find(band) // 3
    right = row.rfind(band) // 3 + 60
    assert 0 <= left < first.width // 2 < right, "Files viewer stage was not visible"
    center = (left + right) // 2
    # The journey's wide Files window uses the 920 px card with 48 px stage insets.
    scale = (right - left) / (920 - 2 * 48)
    footer = next(
        y
        for y in range(first.height // 2, first.height)
        if first.pixel(left + 12, y) != stage_color
    )
    count_area = (
        center - round(28 * scale),
        footer + round(6 * scale),
        round(56 * scale),
        round(36 * scale),
    )
    first_count = first.crop(*count_area)

    def next_image():
        click(desktop, center + round(46 * scale), footer + round(24 * scale))

    for color in colors[1:]:
        desktop.step("click the viewer's right arrow to show the next image")
        last = show(color, next_image)
        trace(b"files-viewer-image-ready")

    assert last.crop(*count_area) != first_count, "Files viewer counter did not advance"

    desktop.step("click the viewer's right arrow at 4 / 4 to return to 1 / 4")
    show(colors[0], next_image, first_count)
    trace(b"files-viewer-image-ready")

    def previous_image():
        click(desktop, center - round(46 * scale), footer + round(24 * scale))

    verify_slide(
        desktop, colors, (left, right), (next_image, previous_image), show, trace, reconfigure
    )
    desktop.key("Escape")
    trace(b"files-viewer-closed")


def verify_broken_image(desktop, listed, trace):
    """Open an undecodable image and wait for the viewer's error pill on the stage."""
    folder = desktop.home / ".viewer-broken"
    folder.mkdir()
    (folder / "broken.png").write_bytes(b"not a png")
    desktop.step("open an undecodable image and see the viewer's error pill")
    open_path(desktop, folder, listed)

    def pill(frame):
        row = frame.row(frame.height // 2)
        center = frame.pixel(frame.width // 2, frame.height // 2)

        return row.find(bytes(STAGE) * 60) >= 0 and center != STAGE

    with deadline("Files viewer did not show the error pill for an undecodable image"):
        frame = desktop.until_frame(pill, trigger=lambda: desktop.key("Home", "Return"))

    capture(frame, "viewer-error-pill")
    desktop.key("Escape")
    trace(b"files-viewer-closed")
