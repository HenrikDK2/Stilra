"""Check viewport geometry and alpha for single-pixel buffers."""

import subprocess as sp

from flow_session import HELPER, line, session
from layout_flow import BG


def single_pixel():
    check_single_pixel("software")


def single_pixel_vk():
    check_single_pixel("vulkan")


def check_single_pixel(renderer):
    with session("--renderer", renderer, env={"WM_VK_RENDER_NODE": "0"}) as s:
        client = s.process([HELPER, "single-pixel"], stdin=sp.PIPE, stderr=sp.PIPE)

        def send(command):
            client.stdin.write(f"{command}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"solid applied")

        def color(r, g, b, a):
            send(f"color {r} {g} {b} {a}")

        send("viewport 40 30")
        color(70 << 24, 70 << 24, 70 << 24, 255 << 24)
        frame = s.frame((149, 99, 70), (150, 100, BG))
        assert frame.pixel(110, 70) == (70, 70, 70)
        send("viewport 100 100")

        # An opaque pixel fills exactly the viewport destination, 100x100 at (110, 70).
        color(90 << 24, 90 << 24, 90 << 24, 255 << 24)
        frame = s.frame((160, 120, 90))

        for x, y in [(110, 70), (209, 70), (110, 169), (209, 169), (160, 120)]:
            assert frame.pixel(x, y) == (90, 90, 90), (x, y, frame.pixel(x, y))

        for x, y in [(109, 70), (210, 70), (110, 69), (110, 170)]:
            assert frame.pixel(x, y) == tuple(BG), (x, y, frame.pixel(x, y))

        # Premultiplied half alpha: the channels add the background's remainder.
        color(64 << 24, 0, 32 << 24, 128 << 24)
        pixel = s.frame().pixel(160, 120)

        for got, source, under in zip(pixel, (64, 0, 32), BG):
            assert abs(got - (source + under * 127 // 255)) <= 2, pixel

        # Fully transparent leaves the background.
        color(0, 0, 0, 0)
        s.frame((160, 120, BG))

        # The client exits when its input closes; its surface leaves with it.
        client.stdin.close()
        assert client.wait() == 0
        s.finish()
