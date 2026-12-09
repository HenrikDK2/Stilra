"""Decode HDR frame codes back to SDR codes and compare them with an SDR-mode frame."""

import struct
from collections import Counter

from hdr_parity import pq_nits
from hdr_sdr_match import (
    BT2020,
    PRIMARIES,
    SRGB,
    WHITE,
    apply,
    basis,
    invert,
    mul,
    pq_code,
    quantize,
)

TOLERANCE = 1


def matrix(native):
    """Linear SDR RGB to linear BT.2020 RGB, the way the compositor builds it."""
    source = basis([quantize(point) for point in PRIMARIES]) if native else basis(SRGB)
    m = mul(invert(basis(BT2020)), source)

    if native:
        m = [[max(value, 0.0) for value in row] for row in m]
        m = [[v / sum(row) for v in row] if abs(sum(row) - 1) < 0.02 else row for row in m]

    return m


def decoder(native):
    """PQ code triple -> SDR code triple (gamma 2.2, 8 bit)."""
    inverse = invert(matrix(native))
    light = [pq_nits(code) / WHITE for code in range(1024)]

    def decode(codes):
        linear = apply(inverse, [light[code] for code in codes])

        return tuple(round(255 * max(value, 0.0) ** (1 / 2.2)) for value in linear)

    return decode


def encoder(native):
    """SDR code triple -> exact PQ code triple, unquantized until the last step."""
    m = matrix(native)

    def encode(rgb):
        return tuple(pq_code(WHITE * value) for value in apply(m, [(c / 255) ** 2.2 for c in rgb]))

    return encode


def compare(hdr, sdr, native):
    """Histogram of per-pixel max channel differences after decoding, and the worst pixels.

    Near black a channel next to brighter ones decodes several codes off even from the
    exact PQ encoding of the SDR pixel: gamma 2.2 is steeper there than 10-bit PQ resolves
    after the inverse matrix. Such a pixel passes, and counts as `quantized`, only while its
    HDR codes are within one PQ code of that exact encoding.
    """
    assert hdr.maxval == 1023 and sdr.maxval == 255, (hdr.maxval, sdr.maxval)
    assert (hdr.width, hdr.height) == (sdr.width, sdr.height)
    decode, encode = decoder(native), encoder(native)

    if (histogram := passing_histogram(hdr, sdr, decode, encode)) is not None:
        return histogram, [], None

    cache = {}
    histogram = Counter()
    worst = []
    box = None
    hdr_bytes, sdr_bytes = bytes(hdr.data), bytes(sdr.data)

    for index in range(hdr.width * hdr.height):
        key = hdr_bytes[6 * index : 6 * index + 6] + sdr_bytes[3 * index : 3 * index + 3]
        result = cache.get(key)

        if result is None:
            codes, want = struct.unpack(">3H", key[:6]), key[6:]
            got = decode(codes)
            difference = max(abs(g - w) for g, w in zip(got, want))

            if difference > TOLERANCE and all(abs(c - e) <= 1 for c, e in zip(codes, encode(want))):
                difference = "quantized"

            result = cache[key] = (difference, got, tuple(want), codes)

        difference, got, want, codes = result
        histogram[difference] += 1

        if difference != "quantized" and difference > TOLERANCE:
            x, y = index % hdr.width, index // hdr.width
            box = (
                (x, y, x, y)
                if box is None
                else (min(box[0], x), min(box[1], y), max(box[2], x), max(box[3], y))
            )

            if len(worst) < 6 or difference > worst[-1][0]:
                worst.append((difference, (x, y), want, got, codes))
                worst.sort(key=lambda entry: -entry[0])
                del worst[6:]

    return histogram, worst, box


def classify(codes, want, decode, encode):
    got = decode(codes)
    difference = max(abs(g - w) for g, w in zip(got, want))

    if difference > TOLERANCE and all(abs(c - e) <= 1 for c, e in zip(codes, encode(want))):
        return "quantized", got

    return difference, got


def passing_histogram(hdr, sdr, decode, encode):
    """The histogram when every pixel passes, counted per distinct pixel pair; else None.

    Pairing the frames' pixels with C-level zips counts a desktop's few thousand distinct
    pairs without a Python step per pixel. A failing pair needs positions for the box and
    worst list, so the caller then walks every pixel.
    """
    pixels = zip(zip(*[iter(bytes(hdr.data))] * 6), zip(*[iter(bytes(sdr.data))] * 3))
    histogram = Counter()

    for (wide, want), count in Counter(pixels).items():
        codes = struct.unpack(">3H", bytes(wide))
        difference, _ = classify(codes, want, decode, encode)

        if difference != "quantized" and difference > TOLERANCE:
            return None

        histogram[difference] += count

    return histogram


def largest(histogram):
    """Largest decoded difference that counts; quantized pixels count as within tolerance."""
    return max((key for key in histogram if key != "quantized"), default=0)


def summary(histogram):
    total = sum(histogram.values())
    buckets = Counter()

    for difference, count in histogram.items():
        if difference == "quantized":
            bucket = "q"
        else:
            bucket = str(difference) if difference <= 4 else "5-15" if difference < 16 else "16+"

        buckets[bucket] += count

    order = ["0", "1", "q", "2", "3", "4", "5-15", "16+"]
    parts = [f"{name}:{buckets[name]}" for name in order if buckets[name]]

    return f"max {largest(histogram)} over {total} px [{' '.join(parts)}]"
