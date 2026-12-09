"""Read, build and compare binary PPM (P6) frames from headless dumps and captures."""

import struct
import zlib
from operator import sub

CHANNELS = 3


def rgb_png(width, height, rows):
    """Encode packed eight-bit RGB rows as a PNG."""

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    data = b"".join(b"\x00" + row for row in rows)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(data))
        + chunk(b"IEND", b"")
    )


class Frame:
    """An RGB frame; 8-bit samples are one byte, deeper samples two bytes big-endian.

    >>> frame = Frame.parse(b"P6\\n2 1\\n255\\n" + bytes([255, 0, 0, 0, 0, 255]))
    >>> frame.pixel(1, 0)
    (0, 0, 255)
    >>> frame.crop(1, 0, 1, 1) == Frame.solid(1, 1, (0, 0, 255))
    True
    """

    def __init__(self, width, height, data, maxval=255):
        self.width = width
        self.height = height
        self.maxval = maxval
        self.data = bytearray(data)
        assert len(self.data) == width * height * CHANNELS * self.sample_size, (
            width,
            height,
            len(self.data),
        )

    @classmethod
    def parse(cls, ppm):
        """Frame from PPM bytes; width, height and depth come from the header."""
        assert ppm[:2] == b"P6", ppm[:16]
        fields = []
        at = 2

        # Exactly one whitespace byte ends the header; pixel bytes may look like whitespace.
        while len(fields) < 3:
            while ppm[at : at + 1].isspace():
                at += 1

            start = at

            while not ppm[at : at + 1].isspace():
                at += 1

            fields.append(int(ppm[start:at]))

        width, height, maxval = fields

        return cls(width, height, ppm[at + 1 :], maxval)

    @classmethod
    def solid(cls, width, height, color, maxval=255):
        """A `width`x`height` frame of one color; an int is a gray level."""
        frame = cls(width, height, bytes(width * height * CHANNELS * (1 + (maxval > 255))), maxval)
        frame.fill(0, 0, width, height, color)

        return frame

    @property
    def sample_size(self):
        """Bytes per color channel."""
        return 2 if self.maxval > 255 else 1

    def _offset(self, x, y):
        assert 0 <= x < self.width and 0 <= y < self.height, (x, y, self.width, self.height)

        return (y * self.width + x) * CHANNELS * self.sample_size

    def _sample(self, color):
        """Raw bytes of one pixel for an int gray level or an (r, g, b) tuple."""
        rgb = (color,) * CHANNELS if isinstance(color, int) else tuple(color)
        assert len(rgb) == CHANNELS and max(rgb) <= self.maxval, (color, self.maxval)

        return struct.pack(f">{CHANNELS}{'H' if self.sample_size == 2 else 'B'}", *rgb)

    def pixel(self, x, y):
        """The (r, g, b) values at `x`,`y`."""
        at = self._offset(x, y)
        code = "H" if self.sample_size == 2 else "B"

        return struct.unpack_from(f">{CHANNELS}{code}", self.data, at)

    def row(self, y):
        """Raw bytes of row `y`."""
        return bytes(self.data[self._offset(0, y) : self._offset(0, y) + self.stride])

    @property
    def stride(self):
        """Bytes per row."""
        return self.width * CHANNELS * self.sample_size

    def fill(self, x, y, width, height, color):
        """Paint a rectangle in place; an int is a gray level."""
        paint = self._sample(color) * width

        if width == 1:
            # A column is one strided write per byte of the pixel.
            first = self._offset(x, y)
            step = self.stride

            for index, value in enumerate(paint):
                self.data[first + index : first + index + step * height : step] = (
                    bytes([value]) * height
                )

            return

        for row in range(y, y + height):
            at = self._offset(x, row)
            self.data[at : at + len(paint)] = paint

    def crop(self, x, y, width, height):
        """The `width`x`height` rectangle whose top-left corner is `x`,`y`."""
        assert x + width <= self.width and y + height <= self.height, (x, y, width, height)
        rows = []

        for row in range(y, y + height):
            at = self._offset(x, row)
            rows.append(self.data[at : at + width * CHANNELS * self.sample_size])

        return Frame(width, height, b"".join(rows), self.maxval)

    def halve(self):
        """Half-size frame: each pixel is the rounded mean of a 2x2 block; odd edges drop."""
        width, height = self.width // 2, self.height // 2

        if self.sample_size == 1:
            return self._halve_bytes(width, height)

        out = Frame.solid(width, height, 0, self.maxval)

        for y in range(height):
            for x in range(width):
                block = [self.pixel(2 * x + dx, 2 * y + dy) for dy in (0, 1) for dx in (0, 1)]
                mean = tuple((sum(p[c] for p in block) + 2) // 4 for c in range(CHANNELS))
                out.fill(x, y, 1, 1, mean)

        return out

    def _halve_bytes(self, width, height):
        """`halve` for 8-bit frames: strided channel slices summed per 2x2 block, stdlib only."""
        stride = self.stride
        data = memoryview(self.data)
        out = bytearray(width * height * CHANNELS)
        step = 2 * CHANNELS

        for y in range(height):
            top = data[2 * y * stride : (2 * y + 1) * stride]
            bottom = data[(2 * y + 1) * stride : (2 * y + 2) * stride]
            line = bytearray(width * CHANNELS)

            for channel in range(CHANNELS):
                samples = zip(
                    top[channel : width * step : step],
                    top[channel + CHANNELS : width * step : step],
                    bottom[channel : width * step : step],
                    bottom[channel + CHANNELS : width * step : step],
                )
                line[channel::CHANNELS] = bytes((a + b + c + d + 2) >> 2 for a, b, c, d in samples)

            out[y * width * CHANNELS : (y + 1) * width * CHANNELS] = line

        return Frame(width, height, out, self.maxval)

    def max_difference(self, other):
        """Largest per-channel difference to a frame of the same size and depth."""
        assert (self.width, self.height, self.maxval) == (other.width, other.height, other.maxval)

        if self.data == other.data:
            return 0

        # Identical rows (most of a mostly-static frame) are skipped with one memcmp each.
        stride = self.stride
        mine, theirs = memoryview(self.data), memoryview(other.data)
        worst = 0

        for y in range(self.height):
            a, b = mine[y * stride : (y + 1) * stride], theirs[y * stride : (y + 1) * stride]

            if a == b:
                continue

            if self.sample_size == 2:
                count = len(a) // 2
                a, b = struct.unpack(f">{count}H", a), struct.unpack(f">{count}H", b)

            worst = max(worst, max(map(abs, map(sub, a, b))))

        return worst

    def ppm(self):
        """The frame as PPM bytes, as the compositor dumps it."""
        return f"P6\n{self.width} {self.height}\n{self.maxval}\n".encode() + bytes(self.data)

    def __eq__(self, other):
        return (
            isinstance(other, Frame)
            and (self.width, self.height, self.maxval) == (other.width, other.height, other.maxval)
            and self.data == other.data
        )

    def __repr__(self):
        return f"Frame({self.width}x{self.height}, maxval={self.maxval})"
