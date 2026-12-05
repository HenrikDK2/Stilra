"""KMS VRR planning, monotonic clock and session controls without a DRM card."""

import os
import subprocess as sp
import time

from flow_session import BIN, HELPER, line, scratch, session
from input_devices import BTN_LEFT, EV_KEY, EV_REL, Fake, REL_X, pointer_to_window
from kms_hdr_flow import edid
from capture_cursor_flow import move

ARGS = ("--planes", "default", "--kms-fake", "clock", "--renderer", "software")


def kms_vrr_plan():
    with scratch() as root:
        config = root / "config"
        config.write_text("output {\n vrr = off\n}\noutput DP-1 {\n vrr = on\n transform = 90\n}\n")
        (root / "edid").write_bytes(edid(False))
        properties = root / "properties"
        properties.write_text(
            "formats XR24\nvrr_capable 50 1\nVRR_ENABLED 51 0\n"
            "rotation 52 1 rotate-0=0 rotate-270=3\n"
        )
        args = [
            BIN / "wm",
            "--backend",
            "kms",
            "--dry-run",
            "--kms-snapshot",
            root,
            "--config",
            config,
            "--output",
            "DP-1",
        ]
        planned = sp.check_output(args, text=True)
        assert "VRR on: VRR_ENABLED id=51 value=1 capable=1" in planned
        assert "DP-1 transform=90 plane rotation id=52 value=8" in planned
        default = sp.check_output([*args[:-1], "DP-2"], text=True)
        assert "VRR off: VRR_ENABLED id=51 value=0 capable=1" in default
        override = sp.check_output([*args, "--vrr", "auto"], text=True)
        assert "VRR auto: VRR_ENABLED id=51 value=0 capable=1" in override
        properties.write_text("formats XR24\nvrr_capable 50 0\nVRR_ENABLED 51 0\n")
        fallback = sp.check_output(args, text=True)
        assert "VRR on: VRR_ENABLED id=51 value=0 capable=0" in fallback
        assert "DP-1 transform=90 composition rotation" in fallback


def kms_vrr_auto():
    with session(*ARGS, config="output {\n vrr = auto\n}\n") as s:
        photo = s.client(95, "fullscreen-initial", "photo")
        s.frame((20, 20, 95))
        photo.terminate()
        photo.wait()
        game = s.client(95, "fullscreen-initial", "game")
        s.frame((20, 20, 95))
        s.send("2")
        line(game.stderr, rb"fullscreen=false")
        s.pixels()
        trace = s.finish()

    assert [row[1] for row in trace if row[0] == "kms-vrr"] == ["0", "1", "0"], trace


def kms_vblank():
    clock_feedback("software")
    slow_repaint()


def kms_vblank_vulkan():
    clock_feedback("vulkan")


def clock_feedback(renderer):
    env = {"WM_BENCH_COMPOSE": "1", "WM_VK_RENDER_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}

    for policy, refresh in (("off", 1_000_000_000 // 60), ("on", 0)):
        with session(*ARGS[:-1], renderer, "--refresh", "60", "--vrr", policy, env=env) as s:
            client = s.process([HELPER, "75", "presentation", "kms"], stderr=sp.PIPE)
            _, output = client.communicate()
            assert client.returncode == 0, output
            trace = s.finish()
            check_flip_times(s.path / "trace")

        if renderer == "vulkan":
            assert any(row[0] == "gpu-compose-ns" for row in trace), trace

        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert [int(row[1]) for row in rows] == [1, 2, 3, 5], output
        assert all(int(row[3]) == refresh for row in rows), rows
        stamps = [int(row[1]) for row in trace if row[0] == "present_kernel_ns"]
        vblanks = {int(row[1]) for row in trace if row[0] == "kms-vblank-ns"}
        assert {int(row[2]) for row in rows} <= vblanks.union(stamps), (rows, trace)
        deadlines = [int(row[1]) for row in trace if row[0] == "kms-repaint-deadline"]

        if refresh:
            assert deadlines, trace

            for due in deadlines:
                stamp = next((stamp for stamp in stamps if stamp > due), None)
                assert stamp is not None, (due, stamps)
                offset = stamp - due - 1_000_000
                missed = (offset + refresh // 2) // refresh
                assert missed >= 0 and abs(offset - missed * refresh) <= 1000, (due, stamp)
        else:
            assert not deadlines, trace


def slow_repaint():
    # A full software repaint can span several refreshes. The fake flip must
    # land on a boundary after the frame is available to submit.
    size = "2560x1440"
    env = {"WM_BENCH_SIZE": size, "WM_BENCH_CONTENT": "synthetic-solid", "WM_BENCH_SHADOW": "1"}

    with session(*ARGS, "--size", size, "--refresh", "1000", "--vrr", "off", env=env) as s:
        client = s.process(
            [BIN / "wm-bench", "surface", "ready-keys", "fullscreen"], stdout=sp.PIPE
        )
        line(client.stdout, b"shown")
        client.terminate()
        client.wait()
        s.finish()
        check_flip_times(s.path / "trace")


def check_flip_times(path):
    raw = [row.split() for row in path.read_text().splitlines()]
    frame = None
    checked = 0

    for stamp, name, *args in raw:
        if name == "frame":
            frame = int(stamp)

        if name == "present_kernel_ns" and frame is not None:
            assert int(args[0]) // 1000 >= frame // 1000, (frame, args)
            frame = None
            checked += 1

    assert checked, raw


def kms_cursor_motion():
    for vrr in ("off", "on"):
        with session(*ARGS, "--vrr", vrr) as s:
            s.pixels()
            move(s, 100, 50)
            s.pixels()
            move(s, 140, 80)
            s.pixels()
            trace = s.finish()

        requests = [" ".join(row) for row in trace if row[0] == "kms"]

        for x, y in ((100, 50), (140, 80)):
            assert any(
                "cursor#40:FB_ID=1000,CRTC_ID=7" in request and f"CRTC_X={x},CRTC_Y={y}," in request
                for request in requests
            ), requests


def kms_session_hotplug():
    with scratch() as nodes, session(*ARGS, env={"WM_TEST_KMS_NODES": str(nodes)}) as s:
        client = s.process([HELPER, "input"], stderr=sp.PIPE)
        line(client.stderr, rb"^input ready$")
        path = nodes / "event0"
        os.mkfifo(path)
        line(s.wm.stderr, rb"fake KMS input added")
        mouse = Fake(path)
        s.stack.callback(mouse.close)
        pointer_to_window(client, mouse)
        mouse.send(time.monotonic_ns() // 1000, (EV_KEY, BTN_LEFT, 1))
        line(client.stderr, rb"^button 272 down$")
        path.unlink()
        line(s.wm.stderr, rb"fake KMS input removed")
        line(client.stderr, rb"^button 272 up$")
        hold = nodes / "hold-flip"
        hold.touch()
        redraw = s.client(95)
        line(s.wm.stderr, rb"fake KMS flip held")
        paused = nodes / "paused"
        paused.touch()
        line(s.wm.stderr, rb"fake KMS draining")
        hold.unlink()
        line(s.wm.stderr, rb"fake KMS paused")
        redraw.terminate()
        redraw.wait()
        os.mkfifo(path)
        paused.unlink()
        line(s.wm.stderr, rb"fake KMS resumed")
        line(s.wm.stderr, rb"fake KMS input added")
        restored = Fake(path)
        s.stack.callback(restored.close)
        restored.send(time.monotonic_ns() // 1000, (EV_REL, REL_X, 4))
        line(client.stderr, rb"^motion ")
        s.pixels()
        trace = s.finish()

    pause = next(i for i, row in enumerate(trace) if row[0] == "kms-pause")
    resume = next(i for i, row in enumerate(trace) if row[0] == "kms-resume")
    assert trace[pause - 1][0] == "present_kernel_ns", trace
    assert all(row[0] != "frame" for row in trace[pause:resume]), trace
    assert any(row[0] == "frame" for row in trace[resume:]), trace
