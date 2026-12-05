"""Full-frame comparisons against software, including committed partial damage."""

import animation_flow
import capture_flow
import capture_hdr_flow
import color_sdr_flow
import yuv_flow
import gpu_hdr_flow
import scale_flow
from share_border_flow import share_hdr
from contextlib import contextmanager
import subprocess as sp
from pathlib import Path
from flow_session import HELPER, line, session
from flow_runner import run
from idle_flow import idle_dim, output_power
from layout_flow import BG, DIM, FOCUS
from multi_output_scale_flow import rotated_pixels
from solid_buffer_flow import single_pixel_vk
import sys


# Software blur rounds differently; ADR 0003 allows two levels for blur and frost.
EFFECT_SCENARIOS = {
    "effects": "app tool {\n opacity = 50%\n blur = 12\n frost = 10%\n}\n",
    "nested": "app tool {\n opacity = 60%\n blur = 40\n}\n",
    "region": None,
}


def patches(s):
    """Background with a white right half; returns a function that adds a gray patch."""
    background = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
    line(background.stderr, b"background ready")

    def patch(x, y, w, h, value):
        background.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
        background.stdin.flush()
        line(background.stderr, b"patch shown")

    patch(160, 0, 160, 240, 255)

    return patch


def snapshots(renderer, scenario):
    env = {"WM_VK_RENDER_NODE": "0"}
    config = EFFECT_SCENARIOS.get(scenario)

    with session("--renderer", renderer, env=env, config=config) as s:
        frames = []

        if scenario == "nested":
            # A filtered float over another: the upper backdrop holds the lower blur.
            patch = patches(s)
            s.client(120, "float", "tool")
            frames.append(s.frame())
            s.client(60, "float", "tool")
            frames.append(s.frame())
            patch(150, 100, 10, 10, 128)
            frames.append(s.frame())
        elif scenario == "region":
            # ext_background_effect region: samples clamp to the region bounds.
            patch = patches(s)
            glass = s.process([HELPER, "blur"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(glass.stderr, b"blur ready")
            frames.append(s.frame())

            for command in ("pending 40 20 50 60", "commit"):
                glass.stdin.write(f"{command}\n".encode())
                glass.stdin.flush()
                line(glass.stderr, b"blur applied")

            frames.append(s.frame())
            patch(150, 100, 10, 10, 128)
            frames.append(s.frame())
        elif scenario == "tiles":
            s.client(31)
            s.client(95)
            frames.append(s.frame())
            s.send("Super+Right")
            frames.append(s.frame())
            assert frames[0] != frames[1], "focus did not change"
        elif scenario == "effects":
            s.client(95)
            frames.append(s.frame())
            tool = s.client(120, "float", "tool")
            frames.append(s.frame())
            s.send("Alt+F4")
            assert tool.wait() == 0
            frames.append(s.frame())
            assert frames[0] == frames[2] and frames[0] != frames[1]
        elif scenario == "direct":
            client = s.process([HELPER, "95", "fullscreen-initial"], stderr=sp.PIPE)
            line(client.stderr, b"entered")
            frames.append(s.frame())
            s.send("2")
            line(client.stderr, rb"^configure 316x236 fullscreen=false$")
            frames.append(s.frame((4, 4, 95)))
        elif scenario == "yuv":
            # NV12 udmabuf, BT.709 limited: decoded on the CPU, then drawn by the renderer.
            client = s.process(
                [HELPER, "95", "dma-yuv:nv12:bt709:limited"], stdin=sp.PIPE, stderr=sp.PIPE
            )
            line(client.stderr, b"dma frame")
            frames.append(s.frame())
            client.stdin.write(b"x")
            client.stdin.flush()
            assert client.wait() == 0
        elif scenario == "popup":
            client = s.client(95, "popup")
            s.send("Escape")
            line(client.stderr, b"menu entered")
            frames.append(s.frame((14, 14, 200)))
            s.send("a", "Escape")
            line(client.stderr, b"dismissed")
            frames.append(s.frame((14, 14, 95)))
        else:
            client = s.client(95, "sub")

            for event in (
                b"cached",
                b"applied",
                b"alpha update opaque",
                b"alpha update translucent",
                b"alpha update dot",
                b"alpha update moved",
            ):
                s.send("Escape")
                line(client.stderr, event)
                frames.append(s.frame())

        rows = s.finish()

        if scenario == "direct":
            paths = [row[1] for row in rows if row[0] == "present"]
            assert paths == ["path=compose", "path=direct", "path=compose"], (renderer, paths)

        if scenario in EFFECT_SCENARIOS:
            # Software builds blur tiles; Vulkan filters backdrops on the GPU.
            built = any(row[0] == "blur-tiles" for row in rows)
            filtered = any(row[0] == "gpu-blur" for row in rows)
            assert (built, filtered) == (renderer == "software", renderer == "vulkan"), renderer

        return frames


def compare(scenario):
    reference = snapshots("software", scenario)
    actual = snapshots("vulkan", scenario)
    tolerance = 2 if scenario in EFFECT_SCENARIOS else 1

    for index, (a, b) in enumerate(zip(reference, actual, strict=True)):
        assert a.max_difference(b) <= tolerance, (scenario, index, a.max_difference(b))


def hdr():
    frames = []

    for renderer in ("software", "vulkan"):
        with session("--renderer", renderer, "--hdr", "on", env={"WM_VK_RENDER_NODE": "0"}) as s:
            s.client(95)
            image = s.frame()
            assert (image.width, image.height, image.maxval) == (320, 240, 1023), image
            frames.append(image)
            s.finish()

    assert frames[0] == frames[1]


def feedback():
    with session("--renderer", "vulkan", env={"WM_VK_RENDER_NODE": "0"}) as s:
        client = s.process([HELPER, "75", "presentation"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        presented = [row.split()[1] for row in output.splitlines() if row.startswith(b"presented ")]
        discarded = [row.split()[1] for row in output.splitlines() if row.startswith(b"discarded ")]
        assert presented == [b"1", b"2", b"3", b"5"], output
        assert discarded == [b"4", b"6", b"7"], output
        s.finish()


@contextmanager
def vulkan_only(*args, env=None, since=None, **options):
    """A Vulkan session whose trace must hold no software-composed frame: every
    measured compose but one still in flight at exit has a GPU completion
    before the next compose."""
    env = {"WM_VK_RENDER_NODE": "0", "WM_BENCH_COMPOSE": "1", **(env or {})}

    with session("--renderer", "vulkan", *args, env=env, **options) as s:
        finish = s.finish

        def checked():
            rows = finish()
            in_flight = False
            start = next(i for i, row in enumerate(rows) if row[0] == since) if since else 0

            for index, row in enumerate(rows[start:], start):
                if row[0] == "compose-ns":
                    assert not in_flight, f"software frame before trace row {index}"
                    in_flight = True
                elif row[0] == "gpu-compose-ns":
                    in_flight = False

            return rows

        s.finish = checked
        yield s


def animations():
    """Open, close (snapshot), retile and workspace slides stay on the GPU."""
    animation_flow.run(vulkan_only, BG, FOCUS, DIM)


def tiled_frames(renderer):
    """Frames of a client committing tiled dma-bufs, and the trace; None without a modifier."""
    # Each commit waits for presentation. This comparison checks pixels and imports.
    env = {"VK_LOADER_LAYERS_DISABLE": "*"}

    with session("--renderer", renderer, "--refresh", "120", env=env) as s:
        client = s.process([HELPER, "95", "dma-gpu-sampled"], stdin=sp.PIPE, stderr=sp.PIPE)

        if line(client.stderr, rb"^gpu (ready|skip)").startswith(b"gpu skip"):
            assert client.wait() == 0
            s.finish()
            return None

        frames = []

        for index in range(3):
            if index:
                line(client.stderr, b"gpu ready")

            client.stdin.write(b"x")
            client.stdin.flush()
            line(client.stderr, b"gpu frame")
            frames.append(s.frame())

        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0

        return frames, s.finish()


def dmabuf_tiled():
    """Vulkan samples tiled client dma-bufs in place and matches the software copy."""
    if not Path("/dev/dri/renderD128").exists():
        return

    reference = tiled_frames("software")

    if reference is None:
        return

    actual, rows = tiled_frames("vulkan")
    imports = [row for row in rows if row[0] == "dmabuf-gpu-texture"]

    # Warm-up and two tiled buffers, each imported once; the reused one hits the cache.
    assert len(imports) == 3, rows
    assert all(row[0] not in ("dmabuf-import", "dmabuf-gpu-texture-failed") for row in rows), rows
    assert any(row[0] == "dmabuf-import" for row in reference[1]), reference[1]

    for index, (a, b) in enumerate(zip(reference[0], actual, strict=True)):
        assert a.max_difference(b) == 0, (index, a.max_difference(b))


def dmabuf_fallback():
    """A sampled dma-buf keeps its pixels when composition falls back to software."""
    if not Path("/dev/dri/renderD128").exists():
        return

    env = {"VK_LOADER_LAYERS_DISABLE": "*"}

    with session("--renderer", "vulkan", env=env, config="") as s:
        client = s.process([HELPER, "95", "dma-gpu-sampled"], stdin=sp.PIPE, stderr=sp.PIPE)

        if line(client.stderr, rb"^gpu (ready|skip)").startswith(b"gpu skip"):
            assert client.wait() == 0
            s.finish()
            return

        for index in range(3):
            if index:
                line(client.stderr, b"gpu ready")

            client.stdin.write(b"x")
            client.stdin.flush()
            line(client.stderr, b"gpu frame")

        sampled = s.frame()

        # A config error banner composes on the CPU, which reads surface pixels.
        (s.path / "config/stilra/config").write_text("not a config line\n")
        line(s.wm.stderr, b"config error")
        fallback = s.frame()

        # The centered banner leaves side strips of the client untouched.
        for x in (0, sampled.width - 40):
            strip = (x, 0, 40, sampled.height)
            assert sampled.crop(*strip) == fallback.crop(*strip), x

        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0
        rows = s.finish()
        assert any(row[0] == "dmabuf-lease-import" for row in rows), rows


def yuv_sampled():
    """Vulkan samples GPU Y'CbCr buffers through a sampler conversion, without a
    copy; pixels match the reference. A new representation imports them again."""
    if not yuv_flow.available():
        return

    env = {"WM_VK_RENDER_NODE": "0", "WM_COPY_FLOW_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}

    with session("--renderer", "vulkan", env=env) as s:
        yuv_flow.show(s, "nv12:bt709:limited", "bt709", False, 2, reconvert=("bt601", True))
        yuv_flow.show(s, "p010:bt2020:limited", "bt2020", False, 3)
        yuv_flow.show(s, "yu12:bt601:limited:t2", "bt601", False, 2)
        rows = s.finish()

    textures = [row for row in rows if row[0].startswith("dmabuf-gpu-texture")]
    assert [row[0] for row in textures] == ["dmabuf-gpu-texture"] * 4, textures


def yuv_bottom():
    if not yuv_flow.available():
        return

    env = {"WM_VK_RENDER_NODE": "0", "WM_COPY_FLOW_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}

    with session("--renderer", "vulkan", env=env) as s:
        yuv_flow.show(s, "nv12:bt709:limited:t4", "bt709", False, 2)
        yuv_flow.show(s, "p010:bt2020:limited:t5", "bt2020", False, 3)
        rows = s.finish()

    assert sum(row[0] == "dmabuf-gpu-texture" for row in rows) == 2, rows


def sdr_capture():
    with vulkan_only(config="output {\n brightness = 50%\n}\n") as s:
        color = color_sdr_flow
        color.assert_near(color.patch_pixel(s, "255 255 255"), (color.code(0.5),) * 3)
        capture = capture_flow.Capture(s)
        capture.request()
        _, pixels = capture.frame()
        x, y = color.PATCH
        offset = (y * 320 + x) * 3
        assert pixels[offset : offset + 3] == bytes([255] * 3)
        capture.stop()
        s.finish()


def auto_without_device():
    with session("--renderer", "auto", env={"WM_VK_RENDER_NODE": "/no-render-device"}) as s:
        s.client(95)
        s.pixels((16, 16, 95))
        s.finish()


if __name__ == "__main__":
    scenarios = ("tiles", "popup", "subsurface", "effects", "nested", "region", "direct", "yuv")
    flows = {name: lambda name=name: compare(name) for name in scenarios}
    flows.update(hdr=hdr, auto=auto_without_device, feedback=feedback, animations=animations)
    flows["idle-dim"] = lambda: idle_dim(vulkan_only)
    flows["output-power-capture"] = lambda: output_power(
        lambda *args: session("--renderer", "vulkan", *args, env={"WM_VK_RENDER_NODE": "0"})
    )
    flows["dmabuf-tiled"] = dmabuf_tiled
    flows["dmabuf-fallback"] = dmabuf_fallback
    flows["yuv-sampled"] = yuv_sampled
    flows["yuv-bottom"] = yuv_bottom
    flows["capture"] = lambda: capture_flow.frames(
        "capture-shm", lambda: vulkan_only(since="capture-session")
    )
    flows["capture-pq"] = lambda: capture_hdr_flow.capture_hdr_negotiated(vulkan_only)
    flows["share-pq"] = lambda: share_hdr("--renderer", "vulkan", env={"WM_VK_RENDER_NODE": "0"})
    flows["sdr-capture"] = sdr_capture
    flows["sdr-response"] = lambda: color_sdr_flow.color_sdr_response(vulkan_only)
    flows["single-pixel"] = single_pixel_vk
    flows["scale-damage"] = lambda: scale_flow.vulkan_damage(vulkan_only)
    flows["rotated-90"] = lambda: rotated_pixels(90, vulkan_only)

    for name in gpu_hdr_flow.SCENARIOS:
        flows[name] = lambda name=name: gpu_hdr_flow.compare(name, vulkan_only)

    sys.exit(run(flows, sys.argv[2:]))
