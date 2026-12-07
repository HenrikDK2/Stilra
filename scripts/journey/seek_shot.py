"""Capture real Seek states through the private screenshot runner."""

from seek import answer_visible, open_seek, position


def capture(desktop):
    shot = desktop.shot
    scale = float(shot.scale)

    for folder in ("Crystal Archive", "Crystal Notes", "Crystal Projects"):
        (desktop.home / "Documents" / folder).mkdir(parents=True)

    before = desktop.until_frame(lambda _: True)
    x, y = position(before, 20, 14, scale)
    area = (x, y, round(280 * scale), round(38 * scale))
    baseline = before.crop(*area)
    opened = desktop.until_frame(
        lambda frame: frame.crop(*area).max_difference(baseline) > 24,
        trigger=lambda: open_seek(desktop, "Super+space"),
    )
    frame = opened

    if shot.state in ("results", "selection"):
        desktop.text("crystal")
        x, y = position(before, 20, 98, scale)
        frame = desktop.until_frame(lambda frame: accent(frame, x, y))

        if shot.state == "selection":
            x, y = position(before, 20, 152, scale)
            frame = desktop.until_frame(
                lambda frame: accent(frame, x, y), trigger=lambda: desktop.key("Down")
            )

        x, y = position(before, 200, 219, scale)
        frame = desktop.until_frame(
            lambda frame: (
                frame.pixel(x, y) != before.pixel(x, y) and frame.pixel(x, y) != opened.pixel(x, y)
            )
        )
    elif shot.state == "arithmetic":
        frame = desktop.until_frame(
            lambda frame: answer_visible(frame, opened, scale=scale),
            trigger=lambda: desktop.text("8*8"),
        )
    elif shot.state == "dismissed":
        desktop.key("Escape")
        desktop.golden(area, baseline, tolerance=2)
        frame = desktop.until_frame(lambda frame: frame.crop(*area).max_difference(baseline) <= 2)

    x, y = position(before, 0, 0, scale)
    shot.save(
        frame, (x - 16, y - 16, round(560 * scale) + 32, round(250 * scale) + 32), physical=True
    )


def accent(frame, x, y):
    red, _, blue = frame.pixel(x, y)
    return red > 145 and red > blue + 50
