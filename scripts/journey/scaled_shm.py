"""A buffer-scale-2 SHM window at output scale 1.15 shows each commit.

At 1.15 a scale-2 buffer is native-scaled: Vulkan samples a buffer-size texture, and after
the first frame commits go pool -> staging -> texture with no CPU pixel copy (C1a). A commit
that missed the texture would leave the previous image on screen.
"""

import subprocess

from visuals import deadline

COMMITS = 4


def read_shown(process):
    for line in process.stdout:
        if line.startswith(b"shown"):
            return

    raise RuntimeError("wm-bench surface step exited before it was shown")


def scaled_shm(desktop):
    desktop.step("repaint a buffer-scale-2 SHM window at output scale 1.15 commit by commit")
    env = desktop.env | {
        "WM_BENCH_SIZE": "1600x1000",
        "WM_BENCH_BUFFER_SCALE": "2",
        "WM_BENCH_DAMAGE": "full",
        "WM_BENCH_CONTENT": "video",
    }
    command = ["wm-bench", "surface", "step"]

    pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE}

    with subprocess.Popen(command, env=env, **pipes) as client:
        try:
            with deadline("the scale-2 SHM window never showed"):
                read_shown(client)
                shown = desktop.until_frame(lambda frame: True)

            for commit in range(COMMITS):
                previous = shown

                def advance():
                    client.stdin.write(b"next\n")
                    client.stdin.flush()

                with deadline(f"scale-2 SHM commit {commit + 1} never reached the screen"):
                    shown = desktop.until_frame(
                        lambda frame, previous=previous: frame.data != previous.data,
                        trigger=advance,
                    )
                    read_shown(client)
        finally:
            client.terminate()
            client.wait(timeout=10)
