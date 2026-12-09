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
            (WM + "handlers/surface/subsurface_commit.rs", "commit"),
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
    "surface-upload-path": ("marker", "upload", [(WM + "profile/surfaces.rs", "upload_routes")]),
    "surface-viewport-fallback": (
        "marker",
        "evidence",
        [(WM + "profile/surfaces.rs", "viewport_fallback")],
    ),
    "commit-copy": (
        "cpu",
        "client-commit",
        [(WM + "state/shm.rs", "copy_shm_damage"), (WM + "state/lazy.rs", "commit_lazily")],
    ),
    "dump-block": (
        "cpu",
        "evidence",
        [("libs/support/trace/src/profile/recorder/pending.rs", "backfill_interval")],
    ),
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
        "span: arg0 surface, arg1 bytes written after row-diff, arg2 declared damage pixels, "
        "arg3 path (0 shm, 1 dmabuf)"
    ),
}

# Wake sources of the main loop (event-handler arg0, `*.wakeups.json` token) known from the
# source: token -> (name, file, Rust constant or None for a literal token in `file`).
# `scripts/profile/evaluate.py` checks each constant evaluates to its token.
GPU = 1 << 60
TOKENS = {
    1: ("client accept", WM + "session/socket.rs", None),
    2: ("wayland clients", WM + "main.rs", None),
    3: ("signals", WM + "main.rs", None),
    4: ("nested host", WM + "backend/nested/host.rs", None),
    5: ("headless tick", WM + "backend/headless/events.rs", None),
    6: ("drm flip events", WM + "backend/kms.rs", None),
    7: ("repaint timer", WM + "backend/kms.rs", None),
    8: ("config saved", WM + "config/notice.rs", None),
    9: ("termination signal", WM + "session/socket.rs", None),
    10: ("overlay timer", WM + "main.rs", None),
    11: ("autostart", WM + "session/autostart.rs", "TOKEN"),
    12: ("capture fence", WM + "capture/mod.rs", "TOKEN"),
    13: ("portal spawn", WM + "session/spawn/portal.rs", "TOKEN"),
    14: ("night light timer", WM + "render/night_light.rs", "TOKEN"),
    15: ("commit timing", WM + "handlers/surface/commit_timing.rs", "TOKEN"),
    16: ("effects prewarm", WM + "render/effects/cache/prewarm.rs", "TOKEN"),
    17: ("map timeout", WM + "diagnostics/mapping.rs", "MAP_TIMEOUT"),
    18: ("config reload", WM + "config/source.rs", "RELOAD_TOKEN"),
    19: ("capture idle pages", WM + "capture/mod.rs", "IDLE_PAGES"),
    20: ("shm pool release", WM + "handlers/surface/shm/warm.rs", "TOKEN"),
    1 << 55: ("input hotplug", WM + "backend/kms/hotplug.rs", "TOKEN"),
    (1 << 55) + 1: ("fake KMS nodes", WM + "backend/kms/fake_clock/controls.rs", "NODES"),
    (1 << 55) + 3: ("KMS devices (logind)", WM + "backend/kms/devices.rs", "TOKEN"),
    (1 << 55) + 4: ("fake vblank", WM + "backend/kms/fake_clock.rs", "CALLBACK_VBLANK"),
    1 << 57: ("logind suspend", WM + "session/idle/logind.rs", "SUSPEND_TOKEN"),
    (1 << 57) + 1: ("system bell", WM + "handlers/session/system_bell.rs", "TOKEN"),
    (1 << 57) + 2: ("profile control", WM + "profile.rs", "TOKEN"),
    (1 << 57) + 3: ("profile bisect timer", WM + "profile.rs", "BISECT_TIMER"),
    (1 << 57) + 16: ("workspace indicator", WM + "render/animation/indicator.rs", "TOKEN"),
    (1 << 57) + 17: ("control socket", WM + "ctl.rs", "TOKEN"),
    1 << 58: ("screensaver bus", WM + "session/idle/screensaver.rs", "TOKEN"),
    1 << 59: ("idle timer", WM + "session/idle.rs", "TOKEN"),
    # Headless and nested only: KMS watches the frame fence as `gpu frame fence`.
    GPU: ("gpu complete", WM + "render/gpu/mod.rs", "COMPLETE"),
    GPU + 1: ("gpu retry timer", WM + "render/gpu/lost.rs", "RETRY"),
    # KMS render fence, watched every GPU frame for the lead's GPU term and capture readback.
    GPU + 2: ("gpu frame fence", WM + "render/gpu/capture.rs", "CAPTURE"),
    GPU + 3: ("gpu staging idle", WM + "render/gpu/staging.rs", "STAGING_IDLE"),
    1 << 62: ("xwayland listener", WM + "xwayland.rs", "LISTENER"),
    (1 << 62) + 1: ("xwayland ready", WM + "xwayland.rs", "READY"),
    (1 << 62) + 2: ("xwayland wire", WM + "xwayland/manager.rs", "WIRE"),
    (1 << 64) - 2: ("dma-buf fence", WM + "handlers/surface/linux_dmabuf_fence.rs", "TOKEN"),
}
# Token ranges: (first, end exclusive, name prefix, file); the name adds the offset.
FAMILIES = (
    (1 << 54, 1 << 55, "evdev input device slot", WM + "backend/kms/hotplug.rs"),
    (1 << 56, (1 << 56) + 16, "fake input device", WM + "input/input_devices/source.rs"),
    (1 << 61, 1 << 62, "security-context listener", WM + "handlers/session/security_context.rs"),
    (1 << 63, (1 << 64) - 2, "xwayland selection transfer", WM + "xwayland/selection.rs"),
)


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
    """Name of a wm main-loop token; unknown tokens say so with their value."""
    if token in TOKENS:
        return TOKENS[token][0]

    for first, end, name, _ in FAMILIES:
        if first <= token < end:
            return f"{name} {token - first}"

    return f"unmapped wm token {token}"


def input_token(token):
    """True for wm tokens that only wake on user input (evdev and fake input devices)."""
    return any(first <= token < end for first, end, _, _ in FAMILIES[:2])


def source_label(component, name, token):
    """Label of a `*.wakeups.json` source: its registered name, or the wm token map."""
    if name:
        return name

    if not token:
        return "idle-timeout"

    return token_name(token) if component == "wm" else f"token {token}"
