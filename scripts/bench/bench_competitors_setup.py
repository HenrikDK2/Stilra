"""Compositor command lines and the private socket wait for the competitor benchmark."""

import os
import time

CASE_WM = "wm"
CASE_KWIN = "kwin"
CASE_HYPRLAND = "hyprland"
SWAY_CASES = ("sway-pixman", "sway-gles2", "sway-vulkan")
CASES = (CASE_WM, CASE_KWIN, *SWAY_CASES, CASE_HYPRLAND)
RENDER_NODE = "/dev/dri/renderD128"
SOCKET_NAME = "bench"
SOCKET_POLL_SECONDS = 0.001
REFRESH_HZ = 120


def compositor_args(case, size, exe, root):
    """Command line that starts `case` headless at `size`, writing configs below `root`."""
    width, height = size.split("x")
    args = [exe]

    if case == CASE_WM:
        args += ["--backend", "headless", "--socket", SOCKET_NAME, "--size", size]
    elif case == CASE_KWIN:
        args += ["--virtual", "--width", width, "--height", height, "--socket", SOCKET_NAME]
    elif case == CASE_HYPRLAND:
        config = root / "hyprland.conf"
        config.write_text(
            f"xwayland {{\n enabled = false\n}}\nmonitor = HEADLESS-1,{size}@{REFRESH_HZ},0x0,1\n"
        )
        args += ["--config", config]
    else:
        config = root / "sway.conf"
        config.write_text(
            "xwayland disable\n"
            "default_border none\n"
            f"output * mode --custom {size}@{REFRESH_HZ}Hz\n"
            "seat seat0 fallback true\n"
        )
        args += ["-d", "-c", config]

    return args


def select_sway_renderer(case):
    """Point wlroots at the headless backend and the renderer named by the case."""
    if case in SWAY_CASES:
        os.environ.update(
            WLR_BACKENDS="headless",
            WLR_RENDERER=case.split("-")[1],
            WLR_RENDER_DRM_DEVICE=RENDER_NODE,
        )


def wait_for_socket(server, root):
    """Poll until the compositor creates its Wayland socket; return the socket name."""
    while True:
        if server.poll() is not None:
            raise RuntimeError("compositor exited before socket")

        for entry in root.iterdir():
            is_wayland_socket = entry.name == SOCKET_NAME or entry.name.startswith("wayland-")

            if entry.is_socket() and is_wayland_socket:
                return entry.name

        time.sleep(SOCKET_POLL_SECONDS)
