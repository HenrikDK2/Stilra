"""Verify that scaled Files artwork and filename captions have visible clearance."""

import re
from collections import Counter
from shutil import copyfile

from files_drag_trash import open_path, save_preview
from files_feedback import discard_old_frames
from files_fixture import APPIMAGE_RGB, fixture_appimages
from visuals import deadline


ARTWORK = re.compile(b"(?:%s){45,}" % re.escape(bytes(APPIMAGE_RGB)))
PILL = bytes.fromhex("1266aa")


def tiles(frame, minimum_width):
    columns = range(362, 900)
    runs = [
        (columns.start + match.start() // 3, columns.start + match.end() // 3)
        for match in ARTWORK.finditer(frame.row(139)[3 * columns.start : 3 * columns.stop])
        if (match.end() - match.start()) // 3 >= minimum_width
    ]

    return runs if len(runs) == 2 else []


def backing(shot, idle, x, y):
    colors = Counter(
        shot.pixel(pixel, row)
        for row in range(y - 12, y + 13)
        for pixel in range(x - 9, x + 12)
        if shot.pixel(pixel, row) != idle.pixel(pixel, row)
        and shot.pixel(pixel, row) != APPIMAGE_RGB
    )

    return colors.most_common(1)[0][0] if colors else None


def text_rows(shot):
    rows = []

    for y in range(shot.height):
        pixels = shot.row(y)

        if any(min(pixels[x : x + 3]) > 155 for x in range(0, len(pixels), 3)):
            rows.append(y)

    return rows


def caption_clearance(frame, rect, tint):
    shot = frame.crop(*rect)
    halo = [y for y in range(shot.height) if bytes(tint) * 5 in shot.row(y)]
    pills = [y for y in range(shot.height) if PILL * 8 in shot.row(y)]
    caption = pills or text_rows(shot)
    assert halo and caption, (tint, halo, caption)

    return caption[0] - halo[-1] - 1


def inspect_caption(desktop, listed):
    discard_old_frames(desktop)
    desktop.step("see space between AppImage artwork and one- and two-line captions at 1.15")
    folder = desktop.home / ".grid-captions"
    image = fixture_appimages(folder)
    (folder / "Malformed.AppImage").unlink()
    copyfile(image, folder / "A.AppImage")
    image.rename(folder / "Paseo-x86_64.AppImage")
    open_path(desktop, folder, listed)

    with deadline("The paired AppImage previews never reached 96px grid zoom"):
        idle = desktop.until_frame(
            lambda frame: bool(tiles(frame, 103)),
            trigger=lambda: desktop.key("Ctrl+2", "Ctrl+0"),
        )

    for size, idle in ((96, idle), (128, None)):
        if idle is None:
            desktop.pointer("move 75 55")
            idle = desktop.until_frame(
                lambda frame: (
                    bool(tiles(frame, 137)) and PILL * 16 not in frame.crop(355, 66, 600, 242).data
                ),
                trigger=lambda: desktop.key("Escape", "Ctrl+="),
            )

        for lines, (left, right) in enumerate(tiles(idle, 103), 1):
            center = (left + right) // 2
            y = 139
            rect = (left - 10, 66, right - left + 20, 12 + round((size + 59) * 1.15))

            desktop.pointer("move 75 55")
            desktop.key("Escape")

            with deadline("The tile did not clear its hover and selection"):
                idle = desktop.until_frame(
                    lambda frame: (
                        frame.pixel(left - 4, y) == frame.pixel(900, y)
                        and PILL * 16 not in frame.crop(*rect).data
                    )
                )

            save_preview(desktop, idle, f"grid-caption-{size}-{lines}-idle", rect)
            label = text_rows(idle.crop(*rect))
            assert label and 1 + sum(b - a > 3 for a, b in zip(label, label[1:])) == lines, label

            def sample(frame):
                return backing(frame, idle, left, y)

            with deadline("The grid tile did not show a hover backing"):
                hover = desktop.until_frame(
                    lambda frame: sample(frame) is not None,
                    trigger=lambda: desktop.pointer(f"move {center} {y}"),
                )

            save_preview(desktop, hover, f"grid-caption-{size}-{lines}-hover", rect)

            with deadline("The grid tile kept its hover tint while pressed"):
                pressed = desktop.until_frame(
                    lambda frame: sample(frame) not in (None, sample(hover)),
                    trigger=lambda: desktop.pointer("button left down"),
                )

            with deadline("The grid tile did not retain selection after release"):
                selected = desktop.until_frame(
                    lambda frame: PILL * 16 in frame.crop(*rect).data,
                    trigger=lambda: desktop.pointer("button left up", "move 75 55"),
                )

            for state, frame in (("hover", hover), ("pressed", pressed), ("selected", selected)):
                name = f"grid-caption-{size}-{lines}-{state}"
                save_preview(desktop, frame, name, rect)
                gap = caption_clearance(frame, rect, sample(frame))
                assert gap >= 2, (name, f"{gap}px between artwork backing and caption")
                print(f"{name}: {gap}px", flush=True)

    desktop.key("Ctrl+0", "Ctrl+1", "Alt+Home")
    listed(desktop.home)
    discard_old_frames(desktop)
