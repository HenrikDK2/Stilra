"""Dashboard row positions, mirroring `drawer/layout.rs` and `drawer/card.rs`
(docs/design/panel/dashboard.md).

All coordinates are output pixels on a layer surface that fills the output height.
"""

PAD = 14
GAP = 8
HEADER_HEIGHT = 32
SLIDER_HEIGHT = 40
# Slider painting uses the stock theme's opaque text-1 color for the knob.
SLIDER_KNOB = bytes.fromhex("eceef2")
TILE_HEIGHT = 52
TILE_WIDTH = 148
MEDIA_HEIGHT = 60
ROW_HEIGHT = 48
CONTENT_X = 94
CONTENT_WIDTH = 304
TRANSPORT_WIDTH = 30
TRACK_LEFT = 44
CHEVRON_ZONE = 36
# The layer surface starts 8 px from the left output edge.
LAYER_MARGIN = 8
# Gap between the glass bottom and the output edge.
BOTTOM_MARGIN = 8
# Detail card: header, row heights, password entry and bottom padding.
CARD_HEADER = 56
CARD_ROW = 36
CARD_SECTION = 28
CARD_LEVEL = 40
CARD_ENTRY = 40
CARD_BOTTOM = 8


class Dashboard:
    """Layout of a dashboard with a battery `header`, `sliders` slider rows (volume first
    when `volume`), `toggles` tiles, a media card and the notifications row (each
    optional) on an output `height` px tall. `card` opens a detail card of `card_height`
    px under the line holding row `card` (`("tile", rank)`, `("slider", index)`,
    `"notifications"`)."""

    def __init__(
        self,
        height,
        toggles,
        sliders=0,
        media=True,
        notifications=True,
        header=False,
        volume=False,
        card=None,
        card_height=0,
    ):
        self.toggles = toggles
        self.volume = volume
        self.header = header
        self.card = None
        cursor = PAD

        if header:
            self.header_y = cursor
            cursor += HEADER_HEIGHT + GAP

        def card_after(line):
            nonlocal cursor

            if card is not None and card in line:
                self.card = (cursor, card_height)
                cursor += card_height + GAP

        self.sliders = []

        for index in range(sliders):
            self.sliders.append(cursor)
            cursor += SLIDER_HEIGHT + GAP
            card_after([("slider", index)])

        self.tiles = []

        for line in range(0, toggles, 2):
            ranks = list(range(line, min(line + 2, toggles)))
            self.tiles += [cursor] * len(ranks)
            cursor += TILE_HEIGHT + GAP
            card_after([("tile", rank) for rank in ranks])

        self.rows = []

        for kind, row_height in [("media", MEDIA_HEIGHT)] * media + [
            ("notifications", ROW_HEIGHT)
        ] * notifications:
            self.rows.append((kind, cursor, row_height))
            cursor += row_height + GAP
            card_after([kind])

        self.content = cursor - GAP + PAD
        self.top = height - BOTTOM_MARGIN - self.content

    def tile_rect(self, rank):
        lone = rank + 1 == self.toggles and self.toggles % 2 == 1
        width = CONTENT_WIDTH if lone else TILE_WIDTH
        x = CONTENT_X + (0 if lone else rank % 2 * (TILE_WIDTH + GAP))

        return x, self.top + self.tiles[rank], width, TILE_HEIGHT

    def tile(self, rank):
        """Center of the switch part of toggle tile `rank` (Wi-Fi, Ethernet, VPN,
        Bluetooth, DND order)."""
        x, y, width, height = self.tile_rect(rank)

        return x + (width - CHEVRON_ZONE) // 2, y + height // 2

    def tile_chevron(self, rank):
        """Center of the chevron part at the right end of a tile."""
        x, y, width, height = self.tile_rect(rank)

        return x + width - CHEVRON_ZONE // 2, y + height // 2

    def row(self, kind, index=0):
        """`(x, y, width, height)` of the `index`-th row of `kind`."""
        if kind == "slider":
            return CONTENT_X, self.top + self.sliders[index], CONTENT_WIDTH, SLIDER_HEIGHT

        found = [row for row in self.rows if row[0] == kind]
        _, y, height = found[index]

        return CONTENT_X, self.top + y, CONTENT_WIDTH, height

    def row_center(self, kind, index=0):
        x, y, width, height = self.row(kind, index)

        return x + width // 2, y + height // 2

    def track(self, index=0, fraction=0.5):
        """Point on slider row `index`'s track at `fraction` of its length."""
        x, y, width, height = self.row("slider", index)
        chevron = self.volume and index == 0
        right = CHEVRON_ZONE + 14 if chevron else 14
        length = width - TRACK_LEFT - right

        return x + TRACK_LEFT + round(length * fraction), y + height // 2

    def knob_x(self, fixture, frame, index=0):
        """Center of the painted knob in track coordinates, or 0 without a knob."""
        left, y = self.track(index, 0)
        right, _ = self.track(index, 1)
        pixels = [
            x
            for x in range(left + LAYER_MARGIN - 8, right + LAYER_MARGIN + 8)
            if fixture.pixel(frame, x, y) == SLIDER_KNOB
        ]

        return sum(pixels) / len(pixels) - LAYER_MARGIN if pixels else 0

    def slider_icon(self, index=0):
        x, y, _, height = self.row("slider", index)

        return x + 20, y + height // 2

    def slider_chevron(self, index=0):
        x, y, width, height = self.row("slider", index)

        return x + width - 20, y + height // 2

    def media_button(self, name):
        """Center of the `prev`, `play` or `next` button on the media card."""
        x, y, width, height = self.row("media")
        left = x + width - 10 - 3 * TRANSPORT_WIDTH
        slot = ("prev", "play", "next").index(name)

        return left + slot * TRANSPORT_WIDTH + TRANSPORT_WIDTH // 2, y + height // 2

    def card_rect(self):
        y, height = self.card

        return CONTENT_X, self.top + y, CONTENT_WIDTH, height

    def card_switch(self):
        x, y, width, _ = self.card_rect()

        return x + width - 30, y + 28

    def card_row(self, index, heights=None):
        """Center of list row `index`; `heights` lists the row heights above it when
        they are not all plain rows."""
        x, y, width, _ = self.card_rect()
        above = sum(heights[:index]) if heights else index * CARD_ROW
        height = heights[index] if heights else CARD_ROW

        return x + width // 2, y + CARD_HEADER + above + height // 2


def card_height(rows=0, sections=0, levels=0, entry=False):
    """Full height of a detail card with these rows (no scrolling)."""
    lines = rows * CARD_ROW + sections * CARD_SECTION + levels * CARD_LEVEL
    lines = lines or CARD_ROW

    return CARD_HEADER + lines + (CARD_ENTRY if entry else 0) + CARD_BOTTOM
