"""Measure wide, color-managed Chromium animation in a private session."""

import json
import os
import re
import socket
import subprocess
import time
from pathlib import Path

import hdr_sdr_match
from apps import application
from visuals import deadline, first_map

REFERENCE_SWATCH = (102, 108, 240)
REFERENCE_SWATCH_PQ = (416, 408, 570)  # sdr-gamut srgb
REFERENCE_SWATCH_NATIVE = hdr_sdr_match.expected(REFERENCE_SWATCH, True)


def configure_output(env, *, hdr):
    if hdr:
        config = Path(env["XDG_CONFIG_HOME"]) / "stilra/config"
        # Fixture panel: the default native gamut maps the swatch to REFERENCE_SWATCH_NATIVE.
        (config.parent / "fixture.edid").write_bytes(hdr_sdr_match.edid())

        with config.open("a") as source:
            source.write("\noutput WM-1 {\n hdr = yes\n}\n")


def run(desktop, *, hdr):
    dmabuf = desktop.env["WM_VK_RENDER_NODE"] != "0"
    tagged = chromium_rgba(desktop, dmabuf=dmabuf, hdr=hdr)

    if dmabuf and desktop.env["WM_BENCH_SIZE"] == "1920x1080":
        shm = chromium_rgba(desktop, dmabuf=False, hdr=hdr)
        desktop.step("compare Chromium reference white across buffer types")
        check_reference_white(tagged[3], shm[3], hdr)

    return tagged


def chromium_variants(renderers):
    if "software" in renderers:
        yield "software", "--fractional-resize"
        yield "software", "--fractional-resize", "--hdr"

    if "vulkan" in renderers:
        yield "vulkan", "--wide"
        yield "vulkan", "--fractional-resize"
        yield "vulkan", "--fractional-resize", "--lavapipe"
        yield "vulkan", "--fractional-resize", "--hdr"


def chromium_rgba(desktop, *, dmabuf, hdr):
    desktop.step("animate Chromium at fractional scale")
    root = Path(desktop.env["HOME"])
    page = root / "rgba.html"
    page.write_text("""<style>
body { margin: 0; background: #666cf0; }
#strip { width: 400px; height: 100vh; background: linear-gradient(65deg,#b32,#b9a);
         will-change: transform; }
</style>
<div id="strip"></div>
<script>
let frame = 0;
addEventListener("keydown", () => {
    if (frame === 25) {
        strip.style.transform = "translateX(160px)";
        return;
    }

    function move() {
        strip.style.transform = "translateX(" + (++frame * 4) + "px)";
        if (frame === 5) console.log("stilra-animation-start");
        if (frame === 25) console.log("stilra-animation-done");
        else requestAnimationFrame(move);
    }
    requestAnimationFrame(move);
});
</script>""")
    mesa = Path(os.environ["WM_APPS_MESA"])
    argv = [
        "env",
        "VK_LOADER_LAYERS_DISABLE=*",
        f"GBM_BACKENDS_PATH={mesa / 'lib/gbm'}",
        "chromium",
        "--no-sandbox",
        "--ozone-platform=wayland",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        "--enable-logging=stderr",
        f"--user-data-dir={root / ('chromium-gpu' if dmabuf else 'chromium-shm')}",
        f"--app={page.as_uri()}",
    ]
    fractional_resize = desktop.env.get("WM_BENCH_SIZE") == "1920x1080"

    if not dmabuf:
        argv.append("--disable-gpu")

    if hdr:
        # Keep the surface SDR so the compositor does the conversion to PQ.
        argv.append("--force-color-profile=srgb")

    if fractional_resize:
        argv.append("--window-size=1440,1000")
    else:
        argv.append("--kiosk")

    started = time.monotonic_ns()
    pause = Path(desktop.env["WM_TEST_ANIMATION_FRAMES_PAUSE"])
    first = None

    def page_loaded(shot):
        strip_red, _, strip_blue = shot.pixel(100, 100)
        page_red, _, page_blue = shot.pixel(600, 100)

        return strip_red > strip_blue + 25 and page_blue > page_red + 20

    with (
        application(desktop, argv, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE) as browser,
        browser.stderr,
    ):
        with deadline("Chromium did not map its window", 12):
            mapped = first_map(desktop, rb'app_id=Some\("chrome-', started)
            surface = int(re.search(rb"\bsurface=(\d+)", mapped)[1])

        # Wait for the strip instead of the empty startup buffer before sending input.
        with deadline("Chromium page content did not appear", 12):
            desktop.until_frame(page_loaded)

        profile_command(desktop, "start")

        pause.touch()

        try:
            desktop.key("space")

            with deadline("Chromium did not finish its 25 animation frames", 30):
                for row in browser.stderr:
                    if b"CONSOLE" in row and b"stilra-animation-start" in row:
                        first = time.monotonic_ns()

                    if b"CONSOLE" in row and b"stilra-animation-done" in row:
                        assert first is not None, "Chromium missed the animation start marker"
                        last = time.monotonic_ns()
                        break
                else:
                    raise AssertionError("Chromium exited before finishing the animation")
        finally:
            pause.unlink()

        def strip_moved(shot):
            red, _, blue = shot.pixel(100, 100)
            return blue > red + 20

        with deadline("Chromium did not move the strip again", 12):
            frame = desktop.until_frame(strip_moved, trigger=lambda: desktop.key("space"))

        if fractional_resize:
            check_fractional_paths(desktop, surface, first, last, dmabuf, hdr)

        assert frame.maxval == (1023 if hdr else 255), frame.maxval
        return surface, first, last, frame.pixel(800, 100)


def profile_command(desktop, command):
    runtime = Path(desktop.env["XDG_RUNTIME_DIR"])
    endpoint = runtime / f"{desktop.env['WAYLAND_DISPLAY']}.profile"

    with deadline(f"compositor profile command timed out: {command}", 12):
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as control:
            name = runtime / "chromium-profile.sock"
            control.bind(str(name))

            try:
                control.sendto(command.encode(), str(endpoint))
                reply = control.recv(4096).decode()
            finally:
                name.unlink()

    assert reply.startswith("ok"), reply


def check_fractional_paths(desktop, surface, first, last, dmabuf, hdr):
    desktop.step("check steady-state Chromium texture paths at fractional scale")
    folder = desktop.home / "chromium-profile"
    profile_command(desktop, f"dump {folder}")
    events = json.loads((folder / "wm.trace.json").read_text())["traceEvents"]
    surface_events = [
        event
        for event in events
        if first <= event["ts"] * 1000 <= last and event.get("args", {}).get("arg0") == surface
    ]
    paths = {event["name"] for event in surface_events}
    assert any(
        event["args"]["arg1"] & 0xFFFF_FFFF == 138 and event["args"]["arg3"] & 3 == 3
        for event in surface_events
        if event["name"] == "surface-buffer-geometry"
    ), "Chromium did not commit a cropped destination at scale 1.15"

    if dmabuf:
        assert any(
            event["args"]["arg1"] >> 32 == int.from_bytes(b"AB24", "little")
            for event in surface_events
            if event["name"] == "surface-buffer"
        ), "Chromium did not commit AB24 dma-bufs"

        if not hdr and desktop.env["STILRA_HEADLESS_RENDERER"] == "vulkan":
            unexpected = {"surface-readback", "surface-resample", "surface-full-upload"}
            assert unexpected.isdisjoint(paths), unexpected.intersection(paths)
            assert "surface-zero-copy" in paths, paths
        else:
            assert "surface-readback" in paths, paths
    else:
        assert "surface-readback" not in paths, paths
        assert any(
            event["args"]["arg1"] & 0xFFFF_FFFF == 1
            for event in surface_events
            if event["name"] == "surface-buffer"
        ), "Chromium did not commit SHM buffers"


def check_reference_white(tagged, shm, hdr):
    # This swatch rounds to the same 8-bit codes with either Chromium transfer.
    expected = REFERENCE_SWATCH_NATIVE if hdr else REFERENCE_SWATCH
    print(f"Chromium reference white: tagged {tagged}, SHM {shm}", flush=True)
    assert all(abs(a - b) <= 1 for a, b in zip(shm, expected)), (shm, expected)
    assert all(abs(actual - reference) <= 1 for actual, reference in zip(tagged, shm)), (
        tagged,
        shm,
    )


def check_trace(logs, trace, window, hdr):
    surface = window[0]

    if hdr:
        logs.begin("check Chromium uses tagged SDR on HDR output")
        assert any(f" color surface={surface} primaries=srgb tf=srgb " in row for row in trace)
        return

    logs.begin("check Chromium dma-buf animation cadence and upload budget")
    check_chromium_cadence(trace, window)


def check_chromium_cadence(trace, window):
    surface, first, last, background = window
    assert any(f" dmabuf surface={surface} fmt=AB24 " in row for row in trace), trace[-10:]
    assert any(f" color surface={surface} primaries=srgb tf=gamma22 " in row for row in trace)
    presents = []
    uploads = []
    sampled = 0
    copied = 0

    for row in trace:
        stamp, event, details = row.split(maxsplit=2)
        stamp = int(stamp)

        if not first <= stamp <= last:
            continue

        if event == "presentation-presented" and details == str(surface):
            presents.append(stamp)
        elif event == "gpu-compose-stages":
            uploads.append(int(details.split()[0].removeprefix("upload_ns=")))
        elif details == str(surface):
            sampled += event == "dmabuf-gpu-color"
            copied += event == "dmabuf-import"

    assert copied == 0 and sampled >= 12, (copied, sampled)
    assert all(
        abs(actual - expected) <= 1 for actual, expected in zip(background, REFERENCE_SWATCH)
    ), background

    assert len(presents) >= 12 and len(uploads) >= 12, (presents, uploads)
    intervals = [end - start for start, end in zip(presents, presents[1:])]
    median = sorted(intervals)[(len(intervals) - 1) // 2]
    print(
        f"Chromium: {len(presents)} presents, median {median / 1e6:.2f} ms, "
        f"peak upload {max(uploads) / 1e6:.2f} ms",
        flush=True,
    )
    assert median < 25_000_000, f"wide Chromium missed cadence: {median / 1e6:.2f} ms"
    assert sorted(uploads)[(len(uploads) * 9 - 1) // 10] < 8_333_333, uploads
