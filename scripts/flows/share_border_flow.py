"""Display-only capture decoration over the private share protocol."""

from capture_flow import background
from flow_session import line, session
from share_flow import FULL, NO_BORDER, crop
from share_portal import portal_session

ROSE = bytes.fromhex("f2555a")


def share_hdr(*extra, env=None):
    """The portal protocol offers packed PQ and delivers the composed HDR frame."""
    from color_tuning_flow import PATCH, show_patch

    with portal_session("--hdr", "on", *extra, env=env) as (s, portal):
        show_patch(s, "255 40 170")
        clean_edge = s.frame().pixel(160, 0)
        portal.ok("source output output WM-1")
        offer = portal.negotiate("session pq output 1 0 0 0")
        assert offer["formats"] == "XR24,XR30", offer

        assert portal.cmd("pool pq 2 1 320 240 1 XR30").startswith("pool pq 320x240")
        portal.ok("arm pq 0")
        frame, pixels = portal.frame("pq")
        assert frame["crop"] == FULL and frame["rects"] == FULL, frame
        edge = 160 * 6
        assert (
            tuple(int.from_bytes(pixels[i : i + 2], "big") for i in range(edge, edge + 6, 2))
            == clean_edge
        )
        s.frame((160, 0, (539, 401, 378)), (160, 2, (188, 188, 188)))

        x, y = PATCH
        start = (y * 320 + x) * 6
        rgb = tuple(int.from_bytes(pixels[i : i + 2], "big") for i in range(start, start + 6, 2))
        assert rgb == s.frame().pixel(x, y) and max(rgb) > 255, rgb

        offer = portal.negotiate("session embedded output 2 0 0 0")
        assert offer["formats"] == "XR24", offer
        s.finish()


def share_border(*extra, env=None):
    """The output ring is display-only, follows live reload and disappears on stop."""
    with portal_session(*extra, env=env, config=NO_BORDER) as (s, portal):
        patch = background(s, 40)
        clean = s.pixels()
        portal.ok("source out output WM-1")
        portal.negotiate("session main out 1 0 0 0")
        portal.cmd("pool main 2")
        portal.ok("arm main 0")
        assert portal.frame("main")[1] == clean == s.pixels()

        config = s.path / "config/stilra/config"
        config.write_text("")
        line(s.wm.stderr, rb"^config ok$")
        s.frame((160, 0, ROSE), (160, 2, 24), (160, 3, ROSE), (160, 4, 40))

        patch(20, 20, 8, 8, 80)
        s.frame((20, 20, 80), (160, 0, ROSE))
        portal.ok("refresh main")
        portal.ok("arm main 0")
        _, captured = portal.frame("main")
        assert ROSE not in captured
        assert crop(captured, 20, 20, 8, 8) == bytes([80] * 8 * 8 * 3)

        config.write_text(NO_BORDER)
        line(s.wm.stderr, rb"^config ok$")
        assert s.pixels() == captured

        config.write_text("")
        line(s.wm.stderr, rb"^config ok$")
        s.frame((160, 0, ROSE))
        portal.ok("stop main")
        assert s.pixels() == captured
        s.finish()


def share_border_window():
    """The ring follows a dragged window and leaves its focus outline outside."""
    from client_protocol_flows import pointer_stream
    from capture_window_flow import SharedWindow, WindowCapture
    from geometry_flow import window_box

    with session(config="app shared {\n floating = yes\n}\n") as s:
        window = SharedWindow(s, 200, plain=True, size=(80, 80))
        original = s.frame()
        left, top = window_box(original, 120, 160, 2, 80)
        focus = original.pixel(160, top)
        capture = WindowCapture(s, size=(80, 80))
        capture.request()
        assert capture.frame()[1] == window.image.data
        s.frame((160, top, focus), (160, top + 2, ROSE))

        pointer = pointer_stream(s)
        pointer("drag", "left", 160, 120)
        pointer("move", 180, 140)
        pointer("button", "left", "up")
        moved = s.frame((180, top + 22, ROSE))
        assert moved.pixel(left + 2, top + 2) != tuple(ROSE)

        window.patch(30, 30, 4, 4, 215)
        capture.request()
        assert capture.frame()[1] == window.image.data

        s.send("Super+2")
        assert ROSE not in s.pixels()
        s.send("Super+1")
        s.frame((180, top + 22, ROSE))
        capture.stop()
        s.frame((180, top + 22, 200))
        s.finish()


def share_portal_window():
    """Picker handle captures a live window on either workspace and tracks buffer size."""
    from capture_window_flow import Image, SharedWindow
    from geometry_flow import window_box
    from share_portal import fields

    with portal_session(config="app shared {\n floating = yes\n}\n") as (s, portal):
        window = SharedWindow(s, 200, plain=True, size=(80, 80))
        _, top = window_box(s.frame(), 120, 160, 2, 80)
        picker = fields(portal.cmd("picker").split())
        handle, _, app, *_ = picker["toplevels"].split(":")
        assert app == "shared", picker

        portal.ok(f"source win toplevel {handle}")
        offer = portal.negotiate("session win win 1 1 0 0")
        assert offer["stream"] == "80x80", offer
        portal.cmd("pool win 2")
        portal.ok("arm win 0")
        assert portal.frame("win")[1] == window.image.data
        s.frame((160, top + 2, ROSE))

        s.send("Super+2")
        assert ROSE not in s.pixels()
        portal.ok("arm win 1")
        window.patch(20, 20, 8, 8, 230)
        assert portal.frame("win")[1] == window.image.data
        window.frame_done()

        window.process.stdin.write(b"resize 64 64\n")
        window.process.stdin.flush()
        line(window.process.stderr, b"patch committed")
        assert portal.cmd("await done:win:") == "event done:win:2"
        assert portal.cmd("pool win 2 2 64 64").startswith("pool win 64x64")
        portal.ok("arm win 0")
        frame, pixels = portal.frame("win")
        assert frame["crop"] == "0,0,64,64", frame
        assert pixels == Image(200, 64, 64).data
        window.frame_done()

        window.close()
        assert portal.cmd("await state:win:3") == "event state:win:3"
        portal.ok("arm win 1")
        assert portal.frame("win")[1] == bytes([16]) * 64 * 64 * 3
        s.finish()
