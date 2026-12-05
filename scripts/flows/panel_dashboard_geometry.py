"""Dashboard row positions, mirroring `drawer/layout.rs` (docs/design/panel/dashboard.md).

All coordinates are output pixels on a layer surface that fills the output height.
"""

PAD = 14
GAP = 8
TILE_HEIGHT = 52
TILE_WIDTH = 148
SLIDER_HEIGHT = 44
MEDIA_HEIGHT = 64
ROW_HEIGHT = 44
CONTENT_X = 94
CONTENT_WIDTH = 304
TRANSPORT_WIDTH = 28
TRACK_LEFT = 46
TRACK_RIGHT_MARGIN = 82
# Gap between the glass bottom and the output edge.
BOTTOM_MARGIN = 8


class Dashboard:
    """Layout of a dashboard with `toggles` tiles, `sliders` slider rows, a media card and
    the notifications row (each optional) on an output `height` px tall."""

    def __init__(self, height, toggles, sliders=0, media=True, notifications=True):
        self.toggles = toggles
        rows = [("slider", SLIDER_HEIGHT)] * sliders
        rows += [("media", MEDIA_HEIGHT)] if media else []
        rows += [("notifications", ROW_HEIGHT)] if notifications else []
        cursor = PAD + (toggles + 1) // 2 * (TILE_HEIGHT + GAP)
        self.rows = []

        for kind, row_height in rows:
            self.rows.append((kind, cursor, row_height))
            cursor += row_height + GAP

        self.content = cursor - GAP + PAD
        self.top = height - BOTTOM_MARGIN - self.content

    def tile(self, rank):
        """Center of toggle tile `rank` (Wi-Fi, Ethernet, VPN, Bluetooth, DND order)."""
        lone = rank + 1 == self.toggles and self.toggles % 2 == 1
        x = CONTENT_X + (CONTENT_WIDTH if lone else TILE_WIDTH) // 2

        if not lone:
            x += rank % 2 * (TILE_WIDTH + GAP)

        return x, self.top + PAD + rank // 2 * (TILE_HEIGHT + GAP) + TILE_HEIGHT // 2

    def tile_chevron(self, rank):
        """Center of the chevron zone at the right end of a tile."""
        x, y = self.tile(rank)
        lone = rank + 1 == self.toggles and self.toggles % 2 == 1
        half = (CONTENT_WIDTH if lone else TILE_WIDTH) // 2

        return x + half - 16, y

    def row(self, kind, index=0):
        """`(x, y, width, height)` of the `index`-th row of `kind`."""
        found = [row for row in self.rows if row[0] == kind]
        _, y, height = found[index]

        return CONTENT_X, self.top + y, CONTENT_WIDTH, height

    def row_center(self, kind, index=0):
        x, y, width, height = self.row(kind, index)

        return x + width // 2, y + height // 2

    def track(self, index=0, fraction=0.5):
        """Point on slider row `index`'s track at `fraction` of its length."""
        x, y, width, height = self.row("slider", index)
        length = width - TRACK_LEFT - TRACK_RIGHT_MARGIN

        return x + TRACK_LEFT + round(length * fraction), y + height // 2

    def slider_icon(self, index=0):
        x, y, _, height = self.row("slider", index)

        return x + 20, y + height // 2

    def media_button(self, name):
        """Center of the `prev`, `play` or `next` button on the media card."""
        x, y, width, height = self.row("media")
        left = x + width - 8 - 3 * TRANSPORT_WIDTH
        slot = ("prev", "play", "next").index(name)

        return left + slot * TRANSPORT_WIDTH + TRANSPORT_WIDTH // 2, y + height // 2
