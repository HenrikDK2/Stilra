"""Exercise thumbnail paint, invalidation and persistent cache in headless files."""

from pathlib import Path

from flow_session import line

JPEG = Path(__file__).resolve().parents[2] / "libs/toolkit/image/tests/images/2x2-baseline.jpg"
WEBP = JPEG.with_name("webp-green.webp")


def thumbnail_fill(app):
    samples = []

    while True:
        message = line(app.stderr, rb"files-(thumbnail hit=|thumbnails-filled)")
        elapsed = int(message.split(b"ns=")[1])

        if b"filled" in message:
            return elapsed, samples

        samples.append((b"hit=1" in message, elapsed))
