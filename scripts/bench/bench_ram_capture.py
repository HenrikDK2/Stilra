"""Screenshot editor and clipboard memory milestones for the private desktop."""

import time

from bench_proc_memory import process_peak
from screenshot import dimensions


def screenshot_rows(stack, desktop, child, capture, size):
    start = time.monotonic_ns()
    desktop.key("Print")
    desktop.mapped(b'namespace="screenshot"')
    shot = capture("screenshot", screenshot_map_ns=time.monotonic_ns() - start)
    pid = next(row["pid"] for row in shot["settled"] if row["name"] == "screenshot")
    width, height = map(int, size.split("x"))
    desktop.pointer(f"move {width // 2} {height // 2}")
    desktop.key("Tab", "Tab", "Tab", "Return", "Return")
    paste = child(
        stack,
        [
            "wl-paste",
            "--type",
            "image/png",
            "--watch",
            "sh",
            "-c",
            'if [ "$CLIPBOARD_STATE" = data ]; then cat >/dev/null && echo copied; fi',
        ],
        desktop.env,
    )

    with process_peak(pid) as peak:
        start = time.monotonic_ns()
        desktop.key("Ctrl+c")
        assert paste.stdout.readline() == b"copied\n"
        export_ns = time.monotonic_ns() - start

    assert dimensions(desktop.run("wl-paste", "--type", "image/png")) == (width, height)
    copied = capture("screenshot-clipboard", export_ns=export_ns, screenshot_peak=peak)
    assert any(row["name"] == "screenshot" for row in copied["settled"])
    paste.terminate()
    paste.wait(timeout=10)
    desktop.run("wl-copy", "--clear")

    return shot, copied
