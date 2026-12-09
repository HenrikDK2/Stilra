"""Output sizes and parallel renderer variants for host journeys."""

import chromium_rgba

# `--captures` reruns these cases at each scale; their steps derive coordinates
# from `captures.scale()` or skip scale variants where a check is scale-specific.
CAPTURE_SCALES = ("1", "2")
SCALE_READY = {"files-trash", "files-compress"}
# Cases that cannot run at 2 yet: Files does not appear in that variant (cause not found).
SCALES_SKIPPED = {"files-compress": ("2",)}


def size(options):
    sizes = {
        "--wide": "5120x1440",
        "--fractional-resize": "1920x1080",
        "--seek-small": "552x414",
        "--seek-wide": "2560x720",
    }

    return next((sizes[option] for option in options if option in sizes), None)


def parallel(cases, renderers):
    if "launcher" in cases:
        for renderer in renderers:
            yield "launcher", renderer, "--seek-small"
            yield "launcher", renderer, "--seek-wide"

    if "windows" in cases:
        for renderer in renderers:
            if renderer != "vulkan":
                yield "windows", renderer, "--wide"

    for case in ("window-move-trails", "window-handle-damage"):
        if case in cases:
            for renderer in renderers:
                yield case, renderer, "--wide"
                yield case, renderer, "--fractional-resize"

    if "dmabuf-rgba" in cases:
        for variant in chromium_rgba.chromium_variants(renderers):
            yield "dmabuf-rgba", *variant
