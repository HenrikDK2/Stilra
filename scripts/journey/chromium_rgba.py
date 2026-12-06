"""Measure wide, color-managed Chromium animation in a private session."""

import os
import re
import subprocess
import time
from pathlib import Path

from apps import application
from visuals import deadline, first_map


def chromium_rgba(desktop):
    desktop.step("animate Chromium with color-managed RGBA dma-bufs")
    root = Path(desktop.env["HOME"])
    page = root / "rgba.html"
    page.write_text("""<style>
body { margin: 0; background: #246; }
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
        f"--user-data-dir={root / 'chromium'}",
        "--kiosk",
        f"--app={page.as_uri()}",
    ]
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
            return surface, first, last, frame.pixel(600, 100)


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
    # Chromium sends #246 at 80 nits. Standard SDR uses 203 nits.
    assert all(abs(actual - expected) <= 5 for actual, expected in zip(background, (22, 45, 67))), (
        background
    )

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
