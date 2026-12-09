"""Default tile drop zone colors, straight RGBA drawn over what lies beneath.

Fill is the `tile-preview` theme token (default: `glass`), the rim is `border`
(libs/services/config/src/theme.rs).
"""

FILL = (0x14, 0x16, 0x1C, 0xC7)
RIM = (0xFF, 0xFF, 0xFF, 0x1F)


def blended(pixel, under, color, tolerance):
    return all(
        abs(value - (back + (tint - back) * color[3] / 255)) <= tolerance
        for value, back, tint in zip(pixel, under, color)
    )


def on_rim(pixel, under, tolerance=4):
    """Whether `pixel` is the drop zone rim blended over `under`."""
    return blended(pixel, under, RIM, tolerance)


def tinted(pixel, under, tolerance=6):
    """Whether `pixel` is the drop zone fill blended over `under`."""
    return blended(pixel, under, FILL, tolerance)
