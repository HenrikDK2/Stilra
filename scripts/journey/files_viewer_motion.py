"""Verify the embedded Image Viewer slides in the direction of navigation."""

from visuals import deadline


def verify_slide(desktop, colors, stage, controls, show):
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
    # One image on an empty stage: its own color serves as the incoming one.
    slide(colors[0], colors[0], lambda: desktop.key("Escape", "Return"), True)
