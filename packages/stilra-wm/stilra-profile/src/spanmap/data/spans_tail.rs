//! Second half of the span table (uploads onwards).

use super::Span;

pub(super) const TAIL: &[Span] = &[
    (
        "surface-full-upload",
        "cpu",
        "upload",
        &[("packages/stilra-wm/wm-gpu/src/lib.rs", "upload_damage")],
    ),
    (
        "surface-damage-upload",
        "cpu",
        "upload",
        &[("packages/stilra-wm/wm-gpu/src/lib.rs", "upload_damage")],
    ),
    (
        "capture-readback",
        "cpu",
        "capture",
        &[(
            "packages/stilra-wm/wm/src/render/gpu/capture.rs",
            "finish_gpu_capture",
        )],
    ),
    (
        "syncobj-wait",
        "wait",
        "client-commit",
        &[(
            "packages/stilra-wm/wm/src/handlers/surface/linux_dmabuf_fence.rs",
            "defer_dma",
        )],
    ),
    (
        "repaint-wait",
        "wait",
        "pacing",
        &[("packages/stilra-wm/wm/src/backend/kms/pacing.rs", "profile_wait")],
    ),
    (
        "repaint-scheduled",
        "marker",
        "pacing",
        &[(
            "packages/stilra-wm/wm/src/backend/kms/pacing.rs",
            "wait_for_repaint",
        )],
    ),
    (
        "surface-buffer",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "attachment")],
    ),
    (
        "surface-buffer-geometry",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "attachment")],
    ),
    (
        "surface-client",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "attachment")],
    ),
    (
        "surface-applied",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "applied")],
    ),
    (
        "surface-owner",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/trace.rs", "trace_frame")],
    ),
    (
        "surface-commit",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "committed")],
    ),
    (
        "surface-lazy-gate",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm-profile-probe/src/surfaces.rs", "lazy_gate")],
    ),
    (
        "shm-route",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/state/shm_gpu.rs", "route")],
    ),
    (
        "surface-buffer-viewport",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm/src/profile/surfaces.rs", "attachment")],
    ),
    (
        "surface-oversized",
        "marker",
        "evidence",
        &[("packages/stilra-wm/wm-profile-probe/src/surfaces.rs", "oversized")],
    ),
    (
        "frame-paint-area",
        "marker",
        "scene",
        &[("packages/stilra-wm/wm/src/render/gpu/scene.rs", "paint_rects")],
    ),
    (
        "surface-upload-path",
        "marker",
        "upload",
        &[(
            "packages/stilra-wm/wm-profile-probe/src/surfaces.rs",
            "upload_routes",
        )],
    ),
    (
        "surface-viewport-fallback",
        "marker",
        "evidence",
        &[(
            "packages/stilra-wm/wm-profile-probe/src/surfaces.rs",
            "viewport_fallback",
        )],
    ),
    (
        "commit-copy",
        "cpu",
        "client-commit",
        &[
            ("packages/stilra-wm/wm/src/state/shm.rs", "copy_shm_damage"),
            ("packages/stilra-wm/wm/src/state/lazy.rs", "commit_lazily"),
        ],
    ),
    (
        "dump-block",
        "cpu",
        "evidence",
        &[(
            "libs/support/trace/src/profile/recorder/pending.rs",
            "backfill_interval",
        )],
    ),
    (
        "control-handler",
        "cpu",
        "evidence",
        &[(
            "libs/support/trace/src/profile/control.rs",
            "dispatch_deferred",
        )],
    ),
];
