"""Panel redraws and usable-area integration in private headless sessions."""

import re
import signal
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from flow_session import BIN, line, session
from layout_flow import FOCUS
from panel_audio_fixture import connected, endpoint
from session_io import dump_frame


def config(color):
    font = Path(__file__).resolve().parents[1] / "crates/shared/font/tests/fixtures/NotoSans.ttf"
    return f"""panel {{
    font = {font}
    mono = {font}
    theme = light
    dock = flow-client
}}
theme {{
    ws-active = #{color}
    hover = #6fc512
    focus = #ef148b
    popover = #493366
}}
"""


def panel_rail():
    with session("--size", "320x720", env={"WM_BENCH_SIZE": "320x720"}) as current:
        # Keep the manually launched panel independent of wm's child supervision.
        path = current.path / "panel-config"
        path.write_text(config("2367ba"))
        current.env["XDG_CACHE_HOME"] = str(current.path / "cache")
        process = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path],
            stderr=subprocess.PIPE,
        )
        log = []

        def wait_paint(expected):
            matching = False

            for record in process.stderr:
                log.append(record)

                if expected.search(record):
                    matching = True

                if matching and b"wl_buffer" in record and b".release" in record:
                    return

            raise AssertionError(b"".join(log[-10:]))

        def check_cell(color, x=24):
            frame = dump_frame(current.fd, current.path / "frame")
            pixels = frame.split(b"\n255\n", 1)[1]
            # Inside the active cell with either compositor margin policy.
            offset = 3 * (320 * 62 + x)
            actual = pixels[offset : offset + 3]
            assert actual == bytes.fromhex(color), (color, actual.hex())

        full = re.compile(rb"wl_surface.*\.damage\(0, 0, 72,")
        wait_paint(full)
        check_cell("2367ba")
        cell = re.compile(rb"wl_surface.*\.damage\(3, 44, 34, 34\)")
        current.send("Super+2")
        wait_paint(cell)
        check_cell("2367ba", x=56)
        current.send("Super+1")
        wait_paint(cell)
        check_cell("2367ba")

        replacement = path.with_suffix(".new")
        replacement.write_text(config("e86735"))
        replacement.replace(path)
        wait_paint(cell)
        check_cell("e86735")

        # Invalid override falls back to the configured light palette.
        path.write_text(config("invalid"))
        wait_paint(cell)
        check_cell("e8930c")
        assert any(b"invalid setting" in record and b"ws-active" in record for record in log)
        assert any(b"set_blur_region" in record for record in log)

        pointer = current.process(
            [BIN / "wm-bench", "pointer", "move", "24", "62"],
            stdout=subprocess.DEVNULL,
        )
        assert pointer.wait() == 0
        wait_paint(cell)
        check_cell("6fc512")
        wait_paint(re.compile(rb"wl_surface.*\.damage\(0, 0, 242, 136\)"))
        preview = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]
        offset = 3 * (320 * 60 + 110)
        assert preview[offset : offset + 3] == bytes.fromhex("493366")
        # Notch tip touches the popup edge at the anchor; rows above it stay clear.
        tip = 3 * (320 * 68 + 82)
        above = 3 * (320 * 52 + 82)
        assert preview[tip : tip + 3] == bytes.fromhex("493366")
        assert preview[above : above + 3] != bytes.fromhex("493366")

        for action in ("down", "up"):
            clicked = current.process(
                [BIN / "wm-bench", "pointer", "button", "left", action],
                stdout=subprocess.DEVNULL,
            )
            assert clicked.wait() == 0

        current.send("Tab")
        wait_paint(re.compile(rb"wl_surface.*\.damage\(3, 8, 66, 34\)"))
        pixels = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]
        # Center of the mode focus ring, accounting for optional compositor margins.
        focus_samples = [3 * (320 * y + x) for x, y in ((36, 8), (44, 16))]
        assert any(pixels[offset : offset + 3].hex() == "ef148b" for offset in focus_samples)
        check_cell("6fc512")

        process.send_signal(signal.SIGTERM)
        _, tail = process.communicate()
        assert process.returncode == 0
        wire = b"".join(log) + tail
        damage = re.findall(rb"\.damage\((\d+), (\d+),", wire)
        # Only the minute clock may submit another buffer between barriers.
        assert sum(int(top) < 600 for _, top in damage) == 10, damage
        assert all(b".damage(" in batch for batch in wire.split(b".attach(")[:-1])
        assert b".frame(" not in wire
        current.finish()


def panel_arrangement():
    with TemporaryDirectory() as cache:
        env = {"WAYLAND_DEBUG": "client", "XDG_CACHE_HOME": cache}

        with session(config=config("2367ba"), env=env) as current:
            line(current.wm.stderr, rb"wl_buffer.*release")
            current.env.pop("WAYLAND_DEBUG")
            window = current.client(57)
            # 72 px exclusive zone plus 8 px margin, then 2 px window border.
            current.pixels((80, 120, FOCUS), (82, 120, 57), (319, 120, FOCUS))
            current.send("Super+n")
            line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 312,")
            line(current.wm.stderr, rb"wl_buffer.*release")
            pixels = current.pixels()
            offset = 3 * (320 * 120 + 220)
            assert pixels[offset : offset + 3] != bytes([57] * 3)
            current.send("Super+s")
            line(current.wm.stderr, rb"wl_surface.*damage\(80, 0, 232,")
            line(current.wm.stderr, rb"wl_buffer.*release")
            status = current.pixels()
            assert pixels != status
            current.send("Tab", "Right")
            line(current.wm.stderr, rb"wl_surface.*damage\(94,")
            line(current.wm.stderr, rb"wl_buffer.*release")
            detail = current.pixels()
            assert detail != status
            current.send("Escape")
            line(current.wm.stderr, rb"wl_surface.*damage\(94,")
            line(current.wm.stderr, rb"wl_buffer.*release")
            assert current.pixels() != detail
            current.send("Escape")
            line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 72,")
            line(current.wm.stderr, rb"wl_buffer.*release")
            current.pixels((220, 120, 57))
            assert window.poll() is None
            current.finish()


def status_frame(current, panel, changed=True):
    if changed:
        # A concurrent minute tick can also request a frame callback.
        line(panel.stderr, rb"wl_surface.*\.damage\(8,")

    line(panel.stderr, b"panel-frame-ready")
    pixels = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]

    return b"".join(pixels[3 * (320 * y + 8) : 3 * (320 * y + 80)] for y in range(420, 618))


def panel_service_pixels():
    size = "320x720"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with session("--size", size, env=env) as current, endpoint(current) as listener:
        path = current.path / "panel-config"
        path.write_text(config("2367ba"))
        panel = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path], stderr=subprocess.PIPE
        )

        empty = status_frame(current, panel, changed=False)

        with connected(listener) as pulse:
            loud = status_frame(current, panel)
            pulse.update(16384)
            quiet = status_frame(current, panel)
            pulse.update(65536)
            restored = status_frame(current, panel)

        assert status_frame(current, panel) == empty
        assert loud == restored
        assert len({empty, loud, quiet}) == 3
        current.finish()


def panel_notification_pixels():
    size = "320x720"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size, "WM_TEST_TIME_SCALE": "1000"}

    with session("--size", size, env=env) as current:
        address = current.env["DBUS_SESSION_BUS_ADDRESS"]
        config_file = current.env.get("DBUS_TEST_SESSION_CONFIG")
        broker = current.process(
            [
                "dbus-daemon",
                f"--config-file={config_file}" if config_file else "--session",
                "--nofork",
                "--print-address=1",
                f"--address={address}",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        line(broker.stdout, b"unix:path=")
        name = "org.freedesktop.Notifications"
        monitor = current.process(
            [
                "dbus-monitor",
                "--address",
                address,
                f"type='signal',member='NameOwnerChanged',arg0='{name}'",
            ],
            stdout=subprocess.PIPE,
        )
        line(monitor.stdout, b"NameAcquired")
        path = current.path / "panel-config"
        path.write_text(config("2367ba"))
        panel = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path],
            stderr=subprocess.PIPE,
        )
        line(monitor.stdout, name.encode())

        def call(*args):
            client = current.process(
                [
                    "busctl",
                    f"--address={address}",
                    "call",
                    name,
                    "/org/freedesktop/Notifications",
                    name,
                    *args,
                ],
                stdout=subprocess.PIPE,
            )
            reply, _ = client.communicate()
            assert client.returncode == 0

            return reply.split()

        call("GetServerInformation")
        line(panel.stderr, b"panel-frame-ready")
        pointer = current.process(
            [BIN / "wm-bench", "pointer", "move", "24", "62"], stdout=subprocess.DEVNULL
        )
        assert pointer.wait() == 0
        line(panel.stderr, rb"\.damage\(3, 44, 34, 34\)")

        empty = status_frame(current, panel, changed=False)
        _, identifier = call(
            "Notify", "susssasa{sv}i", "test", "0", "", "Subject", "", "0", "0", "0"
        )
        badge = status_frame(current, panel)
        call("CloseNotification", "u", identifier)
        assert status_frame(current, panel) == empty != badge
        call("Notify", "susssasa{sv}i", "test", "0", "", "Expiry", "", "0", "0", "60000")
        assert status_frame(current, panel) == badge
        assert status_frame(current, panel) == empty
        call(
            "Notify",
            "susssasa{sv}i",
            "test",
            "0",
            "",
            "Message",
            "",
            "2",
            "inline-reply",
            "Reply",
            "0",
            "0",
        )
        status_frame(current, panel)
        notification_reply(current, panel)
        media_title_pages(current, panel)
        current.finish()


def notification_reply(current, panel):
    for action in (["move", "35", "576"], ["button", "left", "down"], ["button", "left", "up"]):
        pointer = current.process([BIN / "wm-bench", "pointer", *action], stdout=subprocess.DEVNULL)
        assert pointer.wait() == 0

    damage = rb"wl_surface.*damage\(0, 0, 242, 104\)"
    line(panel.stderr, damage)
    line(panel.stderr, rb"wl_buffer.*release")

    for key in ("Down", "Return"):
        current.send(key)
        line(panel.stderr, damage)
        line(panel.stderr, rb"wl_buffer.*release")

    empty = dump_frame(current.fd, current.path / "frame")
    current.send("a")
    line(panel.stderr, damage)
    line(panel.stderr, rb"wl_buffer.*release")
    assert dump_frame(current.fd, current.path / "frame") != empty
    current.send("Return")
    line(panel.stderr, rb"\.damage\(8,")
    line(panel.stderr, rb"wl_buffer.*release")
    current.send("Escape")
    line(panel.stderr, rb"xdg_popup.*\.destroy")


def media_title_pages(current, panel):
    title = "Long mixed-width title · " * 12 + "Final movement"
    current.process([BIN / "examples/panel-player", title])
    line(panel.stderr, b"widget-redraw")
    line(panel.stderr, b"panel-frame-ready")

    for action in (["move", "35", "576"], ["button", "left", "down"], ["button", "left", "up"]):
        pointer = current.process([BIN / "wm-bench", "pointer", *action], stdout=subprocess.DEVNULL)
        assert pointer.wait() == 0

    damage = rb"wl_surface.*damage\(0, 0, 242, 104\)"
    line(panel.stderr, damage)
    line(panel.stderr, rb"wl_buffer.*release")
    first = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]
    current.send("Down")
    line(panel.stderr, damage)
    line(panel.stderr, rb"wl_buffer.*release")
    second = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]
    assert first != second

    for y in range(558, 593):
        start = 3 * (320 * y + 10)
        assert first[start : start + 192] == second[start : start + 192]
