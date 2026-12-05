"""Exercise calibration through the client's Wayland keyboard."""

import subprocess as sp

from flow_session import BIN, app_session, line, session


def calibrate_fractional():
    scaled_calibration("1.25", 150, 256, 192)


def calibrate_integer():
    scaled_calibration("2", 240, 160, 120)


def scaled_calibration(scale, units, width, height):
    preferred = rf"wp_fractional_scale_v1.*\.preferred_scale, \({units}\)".encode()

    with app_session(
        "wm-calibrate",
        "--dry-run",
        ready=preferred,
        config=f"output {{\n scale = {scale}\n}}\n",
        client_env={"WAYLAND_DEBUG": "1"},
    ) as (s, p):
        line(p.stderr, rb"wl_shm_pool.*\.create_buffer\([^,]+, 0, 320, 240, ")
        destination = rf"wp_viewport.*\.set_destination\({width}, {height}\)".encode()
        line(p.stderr, destination)
        line(p.stderr, rb"wl_keyboard.*\.enter")
        # A patch edge must remain crisp on the physical pixel grid.
        s.pixels((19, 110, 0), (20, 110, 189))
        s.send("Escape")
        assert p.wait() == 0


def calibrate():
    original = "# before\r\noutput {  # display\r\n\tpeak  =  800  # panel\r\n}\r\n# after"

    with session(config=original) as s:
        config = s.path / "config/stilra/config"

        def launch(*args):
            p = s.process(
                ["env", "WAYLAND_DEBUG=1", BIN / "wm-calibrate", *args],
                stdout=sp.PIPE,
                stderr=sp.PIPE,
            )
            line(p.stderr, rb"wl_keyboard.*\.enter")

            return p

        p = launch()
        # The preview warning is the only ink between the ramp and the key hint.
        warning = s.frame().crop(0, 160, 320, 7)
        ink = bytes([180]) * 3
        assert any(warning.pixel(x, y) == tuple(ink) for y in range(7) for x in range(320))

        def adjust(key):
            s.send(key)
            line(p.stderr, rb"wl_keyboard.*\.key[, (]")
            line(p.stderr, rb"wl_surface.*\.attach\(")
            line(p.stderr, rb"wl_buffer.*\.release")

        def srgb(nits, white):
            v = min(nits / white, 1)
            return round(255 * (12.92 * v if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055))

        adjust("Right")
        s.pixels((80, 110, srgb(204, 400)))
        adjust("Return")
        s.pixels((160, 110, srgb(1000, 1200)))
        adjust("Return")
        s.pixels((160, 110, srgb(0.200, 204)))
        s.send("Escape")
        assert p.wait() == 0 and config.read_bytes() == original.encode()

        p = launch()
        s.send("Right", "Return", "Left", "Return", "Right", "Return")
        assert p.wait() == 0
        expected = original.replace("800", "950").replace(
            "}", "    reference-white = 204\r\n    min = 0.100\r\n}"
        )
        assert config.read_bytes() == expected.encode()
        line(s.wm.stderr, rb"^config ok$")

        path = s.path / "custom"
        block = b"output {\n    reference-white = 203\n    peak = 1000\n    min = 0.050\n}\n"
        p = launch("--dry-run", "--config", path)
        s.send("Return", "Return", "Return")
        assert p.wait() == 0 and p.stdout.read() == block and not path.exists()
        path.write_bytes(b"# keep")
        p = launch("--config", path)
        s.send("Return", "Return", "Return")
        assert p.wait() == 0 and path.read_bytes() == b"# keep\n" + block
        s.finish()
