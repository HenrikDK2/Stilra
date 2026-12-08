"""Crop a PPM or PNG frame and find colored pixels: `just frame`.

just frame shot.ppm 100 80 300 40            # write the crop as a PNG
just frame shot.png 100 80 300 40 --scale 2  # the rectangle is logical px at scale 2
just frame shot.ppm --find 1266aa            # print bounds of exactly that color
"""

import argparse
import struct
import sys
import zlib
from pathlib import Path

from captures import fit, png
from frame_pixels import Frame

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
CHANNELS = {2: 3, 6: 4}


def unfilter(rows, width, pixel):
    """Undo PNG scanline filters for eight-bit samples."""
    stride = width * pixel
    previous = bytearray(stride)
    out = []

    for row in rows:
        kind, line = row[0], bytearray(row[1:])

        for index in range(stride):
            left = line[index - pixel] if index >= pixel else 0
            up = previous[index]
            corner = previous[index - pixel] if index >= pixel else 0

            if kind == 1:
                line[index] = (line[index] + left) & 255
            elif kind == 2:
                line[index] = (line[index] + up) & 255
            elif kind == 3:
                line[index] = (line[index] + (left + up) // 2) & 255
            elif kind == 4:
                estimate = left + up - corner
                near = min(
                    (abs(estimate - left), 0, left),
                    (abs(estimate - up), 1, up),
                    (abs(estimate - corner), 2, corner),
                )
                line[index] = (line[index] + near[2]) & 255
            else:
                assert kind == 0, f"unknown PNG filter {kind}"

        out.append(bytes(line))
        previous = line

    return out


def read_png(data):
    """Frame from a non-interlaced eight-bit RGB or RGBA PNG."""
    at, chunks, header = len(PNG_SIGNATURE), [], None

    while at < len(data):
        (length,) = struct.unpack_from(">I", data, at)
        tag, body = data[at + 4 : at + 8], data[at + 8 : at + 8 + length]
        at += 12 + length

        if tag == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif tag == b"IDAT":
            chunks.append(body)

    width, height, depth, color, _, _, interlace = header
    assert depth == 8 and color in CHANNELS and not interlace, "only 8-bit RGB(A) PNG"
    pixel = CHANNELS[color]
    raw = zlib.decompress(b"".join(chunks))
    step = width * pixel + 1
    rows = unfilter([raw[y * step : (y + 1) * step] for y in range(height)], width, pixel)
    rgb = b"".join(
        row if pixel == 3 else b"".join(row[x : x + 3] for x in range(0, len(row), 4))
        for row in rows
    )

    return Frame(width, height, rgb)


def load(path):
    data = Path(path).read_bytes()

    return read_png(data) if data.startswith(PNG_SIGNATURE) else Frame.parse(data)


def bounds(frame, color):
    """(x, y, width, height, count) of pixels equal to `color`, or None."""
    xs, ys, count = [], [], 0
    size = frame.sample_size * 3
    needle = struct.pack(f">3{'H' if size == 6 else 'B'}", *color)

    for y in range(frame.height):
        row = frame.row(y)
        at = row.find(needle)

        while at >= 0:
            if at % size == 0:
                xs.append(at // size)
                ys.append(y)
                count += 1

            at = row.find(needle, at + 1)

    if not count:
        return None

    return min(xs), min(ys), max(xs) - min(xs) + 1, max(ys) - min(ys) + 1, count


def main(argv):
    parser = argparse.ArgumentParser(prog="just frame", description=__doc__.splitlines()[0])
    parser.add_argument("path")
    parser.add_argument("rect", nargs="*", type=float, help="x y width height")
    parser.add_argument("--scale", type=float, default=1, help="rect is logical px at this scale")
    parser.add_argument("--find", help="RRGGBB color to locate")
    parser.add_argument("--out", help="PNG path (default /tmp/frame-<name>.png)")
    args = parser.parse_args(argv)

    if len(args.rect) not in (0, 4):
        parser.error("rect needs x y width height")

    frame = load(args.path)
    left, top = 0, 0

    if args.rect:
        x, y, width, height = (round(value * args.scale) for value in args.rect)
        left, top = x, y
        frame = frame.crop(x, y, min(width, frame.width - x), min(height, frame.height - y))

    if args.find:
        color = tuple(bytes.fromhex(args.find))
        found = bounds(frame, color)

        if found is None:
            print(f"#{args.find}: no pixels")
        else:
            x, y, width, height, count = found
            print(f"#{args.find}: x={left + x} y={top + y} w={width} h={height} pixels={count}")

    if args.rect or not args.find:
        suffix = "-".join(str(round(value)) for value in args.rect) or "fit"
        out = Path(args.out or f"/tmp/frame-{Path(args.path).stem}-{suffix}.png")
        shown = frame if args.rect else fit(frame)
        out.write_bytes(png(shown))
        print(f"{out} {shown.width}x{shown.height}")


if __name__ == "__main__":
    main(sys.argv[1:])
