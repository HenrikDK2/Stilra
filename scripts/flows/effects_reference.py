"""Compare a separable checkerboard and two channel ramps to their Gaussian image."""

import math
from session_io import dump_frame
from wallpaper_flow import launch


def axis(values, radius):
    sigma = radius / 2
    taps = [(j, math.exp(-0.5 * (j / sigma) ** 2)) for j in range(-2 * radius, 2 * radius + 1)]
    total = sum(w for _, w in taps)
    padded = [values[0]] * (2 * radius) + values + [values[-1]] * (2 * radius)

    return [
        sum(w * padded[x + j + 2 * radius] for j, w in taps) / total for x in range(len(values))
    ]


def check(session, binary, line, radius, frost):
    # The 16px gap exceeds the radius-4 filter support between clients.
    two = radius == 4 and frost == 20
    outer = 0 if radius in (4, 48) else 7

    def config(opacity):
        return (
            f"window {{\n opacity = {opacity}%\n blur = {radius}\n frost = {frost}%\n}}\n"
            f"gaps {{\n inner = 16\n outer = {outer}\n}}\n"
        )

    width, height = 288, 140

    def signs(n):
        return [1 if (i // 20) % 2 else -1 for i in range(n)]

    def ramp(n):
        return [i * 255 // n for i in range(n)]

    xs, ys = signs(width), signs(height)
    blue, green = ramp(width), ramp(height)
    red = {v: bytes(20 if u * v == 1 else 255 for u in xs) for v in (-1, 1)}
    wallpaper = bytearray(width * height * 3)
    wallpaper[::3] = b"".join(red[v] for v in ys)
    wallpaper[1::3] = b"".join(bytes([v]) * width for v in green)
    wallpaper[2::3] = bytes(blue) * height

    with session("--size", f"{width}x{height}", config=config(100)) as s:

        def pixels():
            header, data = dump_frame(s.fd, s.path / "frame").split(b"\n255\n", 1)
            assert header == f"P6\n{width} {height}".encode()

            return data

        image = s.path / "checker.ppm"
        image.write_bytes(f"P6\n{width} {height}\n255\n".encode() + wallpaper)
        launch(s, binary, line, "-i", str(image), "-m", "stretch")
        assert pixels() == wallpaper
        s.client(36, "solid-glass")
        frames = {100: pixels()}

        for opacity in (75, 50):
            (s.path / "config/stilra/config").write_text(config(opacity))
            line(s.wm.stderr, b"^config ok$")

            if two and opacity == 50:
                s.client(36, "solid-glass")

            frames[opacity] = pixels()

        s.finish()

    xs, ys = axis(xs, radius), axis(ys, radius)
    blue, green = axis(blue, radius), axis(green, radius)
    results = []

    for opacity, frame in frames.items():
        spans = [(0, 136), (152, width)] if two and opacity == 50 else [(outer, width - outer)]
        results.append(
            compare(
                frame,
                wallpaper,
                width,
                height,
                outer,
                spans,
                xs,
                ys,
                blue,
                green,
                radius,
                opacity,
                frost,
            )
        )

    assert all(results)


def compare(
    frame, wallpaper, width, height, outer, spans, xs, ys, blue, green, radius, opacity, frost
):
    alpha = opacity / 100
    gain = (1 - alpha) * (1 - frost / 100)
    bias = 36 * alpha + 192 * (1 - alpha) * frost / 100
    blue = bytes(round(bias + gain * v) for v in blue)
    green = bytes(round(bias + gain * v) for v in green)
    reds = {v: bytes(round(bias + gain * (137.5 - 117.5 * u * v)) for u in xs) for v in set(ys)}
    maximum = total = count = 0
    peak_line_mean = 0
    previous = {}
    seam_jump = 0
    columns = dict.fromkeys((127, 128, 255, 256), 0)
    samples = columns.copy()

    for y in range(height):
        offset = y * width * 3
        row = frame[offset : offset + width * 3]
        outside = bytearray(row)
        reference = bytearray(wallpaper[offset : offset + width * 3])

        for left, right in spans:
            if not outer <= y < height - outer:
                continue

            outside[left * 3 : right * 3] = reference[left * 3 : right * 3]

            if not outer + 2 <= y < height - outer - 2:
                continue

            a, b = left + 2, right - 2
            expected = bytearray((b - a) * 3)
            expected[::3] = reds[ys[y]][a:b]
            expected[1::3] = bytes([green[y]]) * (b - a)
            expected[2::3] = blue[a:b]
            residual = [p - q for p, q in zip(row[a * 3 : b * 3], expected)]

            if y % 128 == 0 and a in previous:
                seam_jump = max(seam_jump, max(abs(p - q) for p, q in zip(residual, previous[a])))

            if y % 128 == 127:
                previous[a] = residual

            for x in (128, 256):
                if a < x < b:
                    i = (x - a) * 3
                    seam_jump = max(
                        seam_jump, max(abs(residual[k] - residual[k - 3]) for k in range(i, i + 3))
                    )

            errors = list(map(abs, residual))
            maximum = max(maximum, max(errors))
            total += sum(errors)
            count += len(errors)

            if y % 128 in (127, 0):
                peak_line_mean = max(peak_line_mean, sum(errors) / len(errors))

            for x in (127, 128, 255, 256):
                if a <= x < b:
                    idx = (x - a) * 3
                    columns[x] += sum(errors[idx : idx + 3])
                    samples[x] += 3

        assert outside == reference, y

    peak_line_mean = max(
        [peak_line_mean] + [v / samples[x] for x, v in columns.items() if samples[x]]
    )
    print(
        f"r{radius} o{opacity} f{frost} max {maximum} mean {total / count:.3f} seam {peak_line_mean:.3f} jump {seam_jump}",
        flush=True,
    )

    return maximum <= 6 and seam_jump <= 3 and max(total / count, peak_line_mean) <= 1.5
