"""Maintained map from compositor trace names to cost kind and code entry points.

`scripts/profile/check-diagnosis.py` verifies every entry: the emitting name must appear in
Rust source, the function must exist in the file, and the name must be listed in
docs/performance/trace-contract.md#span-source-map. Update all three together.
"""

WM = "packages/wm/wm/src/"

# kind: cpu = main-thread CPU work, wait = blocked or asynchronous wait (not CPU),
# marker = instant or gauge that carries evidence but no cost of its own.
# stage: pipeline area used in episode cost tables.
SPANS = {
    "event-handler": ("cpu", "dispatch", [(WM + "main.rs", "run")]),
    "client-commit": (
        "cpu",
        "client-commit",
        [
            (WM + "handlers/surface/subcompositor.rs", "commit"),
            (WM + "handlers/surface/shm.rs", "copy_damage"),
        ],
    ),
    "commit-schedule": (
        "cpu",
        "client-commit",
        [(WM + "handlers/surface/commit_timing.rs", "schedule_commits")],
    ),
    "prepare-draw": ("cpu", "scene", [(WM + "state/pass.rs", "before_draw")]),
    "wayland-flush": ("cpu", "dispatch", [(WM + "state/pass.rs", "flush_wayland")]),
    "compose": ("cpu", "compose", [(WM + "render/entry.rs", "compose")]),
    "damage": ("cpu", "compose", [(WM + "render/gpu/mod.rs", "merge_dirty")]),
    "upload": ("cpu", "compose", [(WM + "render/gpu/compose.rs", "draw_scene")]),
    "blur": ("cpu", "compose", [(WM + "render/gpu/compose.rs", "draw_scene")]),
    "scale": ("cpu", "compose", [(WM + "state/scaled.rs", "finish_scaled_import")]),
    "icc": ("cpu", "compose", [(WM + "render/gpu/color.rs", "upload")]),
    "record": ("cpu", "compose", [(WM + "render/gpu/compose.rs", "record_and_submit")]),
    "submit": ("cpu", "compose", [(WM + "render/gpu/compose.rs", "record_and_submit")]),
    "fence": (
        "wait",
        "compose",
        [(WM + "render/gpu/kms.rs", "kms_compose"), (WM + "render/gpu/mod.rs", "headless_compose")],
    ),
    "frame-callbacks": ("cpu", "frame-callbacks", [(WM + "state/frame_callbacks.rs", "callbacks")]),
    "presentation-feedback": ("cpu", "flip", [(WM + "backend/kms/timing.rs", "complete")]),
    "surface-scene": ("cpu", "scene", [(WM + "render/gpu/scene.rs", "draw")]),
    "surface-import": ("cpu", "surface-import", [(WM + "render/gpu/dmabuf.rs", "sample")]),
    "surface-cpu-conversion": (
        "cpu",
        "surface-import",
        [(WM + "handlers/surface/linux_dmabuf_yuv.rs", "import_yuv")],
    ),
    "surface-resample": ("cpu", "surface-import", [(WM + "profile/surfaces.rs", "resample")]),
    "surface-readback": (
        "cpu",
        "surface-import",
        [(WM + "handlers/surface/linux_dmabuf_import.rs", "profile_readback")],
    ),
    "surface-full-upload": ("cpu", "upload", [(WM + "render/gpu/damage.rs", "upload_damage")]),
    "surface-damage-upload": ("cpu", "upload", [(WM + "render/gpu/damage.rs", "upload_damage")]),
    "capture-readback": ("cpu", "capture", [(WM + "render/gpu/capture.rs", "finish_gpu_capture")]),
    "syncobj-wait": (
        "wait",
        "client-commit",
        [(WM + "handlers/surface/linux_dmabuf_fence.rs", "defer_dma")],
    ),
    "repaint-wait": ("wait", "pacing", [(WM + "backend/kms/pacing.rs", "profile_wait")]),
    "repaint-scheduled": ("marker", "pacing", [(WM + "backend/kms/pacing.rs", "wait_for_repaint")]),
    "surface-buffer": ("marker", "evidence", [(WM + "profile/surfaces.rs", "attachment")]),
    "surface-buffer-geometry": ("marker", "evidence", [(WM + "profile/surfaces.rs", "attachment")]),
    "surface-client": ("marker", "evidence", [(WM + "profile/surfaces.rs", "attachment")]),
    "surface-applied": ("marker", "evidence", [(WM + "profile/surfaces.rs", "applied")]),
    "surface-owner": ("marker", "evidence", [(WM + "trace.rs", "trace_frame")]),
    "surface-commit": ("marker", "evidence", [(WM + "profile/surfaces.rs", "committed")]),
    "surface-lazy-gate": ("marker", "evidence", [(WM + "profile/surfaces.rs", "lazy_gate")]),
    "surface-buffer-viewport": ("marker", "evidence", [(WM + "profile/surfaces.rs", "attachment")]),
    "surface-oversized": ("marker", "evidence", [(WM + "profile/surfaces.rs", "oversized")]),
    "frame-paint-area": ("marker", "scene", [(WM + "render/gpu/scene.rs", "paint_rects")]),
    "control-handler": (
        "cpu",
        "evidence",
        [("libs/support/trace/src/profile/control.rs", "dispatch_deferred")],
    ),
}

# Events a future wm build may emit. The report uses them when present and lists them
# as missing evidence otherwise; they are not part of the checked map until emitted.
OPTIONAL = {
    "focus-change": (
        "arg0 previous surface, arg1 new surface, arg2 cause (0 keyboard, 1 pointer, 2 other)"
    ),
    "window-grab": (
        "span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers the drag"
    ),
    "frame-paint-area": (
        "instant: arg0 frame id, arg1 painted pixels, arg2 damaged pixels, arg3 output id"
    ),
    "commit-copy": (
        "span: arg0 surface, arg1 bytes copied, arg2 damage pixels, arg3 path (0 shm, 1 dmabuf)"
    ),
}

# Wake sources of the main loop (event-handler arg0) known from the source.
TOKENS = {
    10: ("overlay expiry", WM + "handlers/session/system_bell.rs"),
    11: ("autostart", WM + "session/autostart.rs"),
    12: ("capture", WM + "capture/mod.rs"),
    13: ("portal spawn", WM + "session/spawn/portal.rs"),
    14: ("night light", WM + "render/night_light.rs"),
    15: ("commit timing", WM + "handlers/surface/commit_timing.rs"),
    16: ("effects prewarm", WM + "render/effects/cache/prewarm.rs"),
    18: ("config reload", WM + "config/source.rs"),
}


def kind(name):
    row = SPANS.get(name)
    return row[0] if row else None


def stage(name):
    row = SPANS.get(name)
    return row[1] if row else None


def entries(*names):
    """Return `file::function` strings (short path under the wm source root)."""
    found = []

    for name in names:
        for path, function in SPANS[name][2]:
            text = f"{path.removeprefix(WM)}::{function}"

            if text not in found:
                found.append(text)

    return found


def token_name(token):
    if token in TOKENS:
        return TOKENS[token][0]

    if token >> 59 == 1:
        return "idle notifier"

    if token >> 58 == 1:
        return "screensaver"

    if token >> 57 == 1:
        return "system bell or profiler"

    if token >> 56 == 1:
        return "input device"

    if token >> 55 == 1:
        return "KMS device or hotplug"

    if token >> 54 == 1:
        # The wm registers each opened evdev device by name; this is an unnamed one.
        return f"evdev input device (slot {token - (1 << 54)})"

    return "wayland client or backend fd"
