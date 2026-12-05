"""Portal stream rows of bench-capture: wm_share_v1 copies, compose under a share, idle."""

import subprocess as sp
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True
from flow_session import BIN, line
from share_portal import fields, portal_session

import bench_paths
from bench_session import sample

CONTENT = {
    "full": {"WM_BENCH_CONTENT": "photo", "WM_BENCH_DAMAGE": "full"},
    "window": {"WM_BENCH_CONTENT": "text", "WM_BENCH_DAMAGE": "25%"},
    "typing": {"WM_BENCH_CONTENT": "text", "WM_BENCH_DAMAGE": "cell"},
}
WARMUP = 8


def portal_copies(size, content, stream, frames, embedded=False, window=False):
    """Copy microseconds per wm_share_v1 frame at `stream` size (native or half)."""
    environment = {"WM_BENCH_SIZE": size, **CONTENT[content]}
    width, height = (int(n) for n in size.split("x"))

    if stream == "half":
        width, height = width // 2, height // 2

    with portal_session("--size", size, env=environment, config="") as (s, portal):
        surface = s.process(
            [BIN / "wm-bench", "surface", "animate"], stdout=sp.PIPE, stderr=sp.DEVNULL
        )
        line(surface.stdout, b"enter")

        if embedded:
            sp.run(
                [BIN / "wm-bench", "pointer", "move", "200", "200"],
                env=s.env,
                stdout=sp.DEVNULL,
                check=True,
            )

        if window:
            picker = fields(portal.cmd("picker").split())
            handle = picker["toplevels"].split(":", 1)[0]
            assert handle.isdecimal(), picker
            portal.ok(f"source out toplevel {handle}")
        else:
            portal.ok("source out output WM-1")

        cursor = 2 if embedded else 1
        offer = portal.negotiate(f"session bench out {cursor} 0 {width} {height}")
        assert offer["stream"] == f"{width}x{height}", offer
        portal.cmd("pool bench 4")

        for index in range(frames + WARMUP):
            portal.ok(f"arm bench {index % 4}")
            portal.frame("bench", pixels=False)

        events = s.finish()

    delivered = [row for row in events if row[0] == "capture-frame"][WARMUP:]
    assert len(delivered) == frames, len(delivered)

    if window:
        assert any("src=toplevel:" in " ".join(row) for row in events), events

    return (
        [int(row[5].removeprefix("copy-ns=")) / 1000 for row in delivered],
        [int(row[6].removeprefix("worker-ns=")) / 1000 for row in delivered],
    )


def share_compose(size, shared, frames, border=None):
    """Display compose microseconds of full-damage photo, with or without an output portal stream.

    The stream re-arms at once after every frame: worker copies overlap every compose.
    """
    environment = {"WM_BENCH_SIZE": size, "WM_BENCH_COMPOSE": "1", **CONTENT["full"]}
    renderer = ()
    config = ""
    timing = "compose-ns"

    if border is not None:
        renderer = ("--renderer", "vulkan")
        environment.update(WM_VK_RENDER_NODE="0", VK_LOADER_LAYERS_DISABLE="*")
        config = "screenshare {\n border = " + ("yes" if border else "no") + "\n}\n"
        timing = "gpu-compose-ns"

    with portal_session("--size", size, *renderer, env=environment, config=config) as (s, portal):
        surface = s.process(
            [BIN / "wm-bench", "surface", "animate"], stdout=sp.PIPE, stderr=sp.DEVNULL
        )
        line(surface.stdout, b"enter")

        if shared:
            portal.ok("source out output WM-1")
            offer = portal.negotiate("session bench out 1 0 0 0")
            portal.cmd("pool bench 4")
            assert offer["serial"], offer

            for index in range(frames + WARMUP):
                portal.ok(f"arm bench {index % 4}")
                portal.frame("bench", pixels=False)
        else:
            # Unshared, the photo animates at the output rate meanwhile.
            time.sleep(1)

        events = s.finish()

    nanos = [int(row[1]) for row in events if row[0] == timing][WARMUP:]
    assert nanos, timing

    return [n / 1000 for n in nanos]


def portal_idle(size):
    """Wakeups per second and PSS while a portal capture is armed on static content."""
    with portal_session("--size", size, env={"WM_BENCH_SIZE": size}, config="") as (s, portal):
        surface = s.process(
            [BIN / "wm-bench", "surface", "still"], stdout=sp.PIPE, stderr=sp.DEVNULL
        )
        line(surface.stdout, b"enter")
        portal.ok("source out output WM-1")
        portal.negotiate("session idle out 1 0 0 0")
        portal.cmd("pool idle 4")
        portal.ok("arm idle 0")
        portal.frame("idle")
        portal.ok("arm idle 0")
        before = sample(s.wm.pid)
        time.sleep(1)
        after = sample(s.wm.pid)
        events = s.finish()

    assert any(row[0] == "capture-idle" for row in events), events

    return after["voluntary"] - before["voluntary"], after["pss_kib"]
