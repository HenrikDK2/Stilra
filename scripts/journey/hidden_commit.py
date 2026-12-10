"""A frame committed while its window's workspace is hidden shows when the workspace returns.

`wm-bench surface step` commits one frame per `next` line. A hidden window that the
compositor holds only as a texture keeps no pixels: the hidden commit goes to the texture
(`packages/wm/wm/src/render/gpu/compose.rs`), and the first frame back must show it, not
the frame from before the workspace was left.
"""

import subprocess

from frame_settle import latest_name, quiet_frame
from scaled_shm import read_shown
from visuals import deadline

# Inside the tiled window, away from its edges.
AREA = (700, 300, 400, 300)


def hidden_commit(desktop):
    desktop.step("commit to a window while its workspace is hidden")
    env = desktop.env | {"WM_BENCH_DAMAGE": "full", "WM_BENCH_CONTENT": "video"}
    pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE}

    with subprocess.Popen(["wm-bench", "surface", "step"], env=env, **pipes) as client:
        try:
            with deadline("the SHM window never showed"):
                read_shown(client)

            # A second visible frame: by now the window is held as the renderer holds it.
            client.stdin.write(b"next\n")
            client.stdin.flush()

            with deadline("the second frame never showed"):
                read_shown(client)

            before = quiet_frame(desktop, latest_name(desktop), 0.5, 0.5, 3).crop(*AREA)
            assert max(before.data) > 60, "the SHM window is black before it is hidden"

            desktop.key("Super+2")
            quiet_frame(desktop, latest_name(desktop), 0.3, 0.5, 3)
            # A hidden surface gets no frame callback: this commit is not acknowledged.
            client.stdin.write(b"next\n")
            client.stdin.flush()
            quiet_frame(desktop, latest_name(desktop), 0.5, 0.5, 3)

            since = latest_name(desktop)
            desktop.key("Super+1")
            after = quiet_frame(desktop, since, 0.3, 0.5, 3).crop(*AREA)
            assert max(after.data) > 60, "the window is black after its workspace returned"
            difference = after.max_difference(before)
            assert difference > 8, f"the frame committed while hidden does not show: {difference}"
        finally:
            client.terminate()
            client.wait(timeout=10)
