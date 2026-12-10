"""A window whose client does not repaint keeps its content through a Vulkan device loss.

`wm-bench surface step` commits one frame and then waits: it acknowledges a configure of
unchanged size without drawing, like any client with nothing new to show, and it keeps
its buffers. The compositor holds such a window only as a texture, which dies with the
device. The software frames that follow must still show the window: the image is read
again from the buffer the client last committed
(`packages/wm/wm/src/state/shm_restore.rs`).

Needs `WM_TEST_DEVICE_LOST` in the session environment (Vulkan runs); without it the case
has nothing to check and returns.
"""

import subprocess

from frame_settle import latest_name, quiet_frame
from scaled_shm import read_shown
from visuals import deadline

# Inside the tiled window, away from its edges.
AREA = (700, 300, 400, 300)
LOST = "Vulkan device lost: simulated VK_ERROR_DEVICE_LOST"


def foreign(desktop):
    if "WM_TEST_DEVICE_LOST" not in desktop.env:
        return

    desktop.step("show a window that draws once and keeps its buffer")
    trigger = desktop.home / "lose-vulkan"
    env = desktop.env | {"WM_BENCH_DAMAGE": "full", "WM_BENCH_CONTENT": "video"}
    pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE}

    with subprocess.Popen(["wm-bench", "surface", "step"], env=env, **pipes) as client:
        try:
            with deadline("the idle SHM window never showed"):
                read_shown(client)

            baseline = quiet_frame(desktop, latest_name(desktop), 0.5, 0.5, 3).crop(*AREA)
            assert max(baseline.data) > 60, "the idle SHM window is black before the loss"

            trigger.touch()
            # Leaving the workspace composes frames: the first submit fails.
            desktop.step(
                "lose the Vulkan device while the window is on another workspace",
                [("renderer", LOST, "The test injects one failed Vulkan submit")],
            )
            desktop.key("Super+2")
            quiet_frame(desktop, latest_name(desktop), 0.3, 0.5, 3)
            assert not trigger.exists(), "the device loss was not injected"
            since = latest_name(desktop)
            desktop.key("Super+1")
            after = quiet_frame(desktop, since, 0.3, 0.5, 3)
            difference = after.crop(*AREA).max_difference(baseline)
            assert difference <= 2, f"idle window lost its content with the device: {difference}"
        finally:
            client.terminate()
            client.wait(timeout=10)
