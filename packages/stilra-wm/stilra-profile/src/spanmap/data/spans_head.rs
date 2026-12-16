//! First half of the span table (dispatch through surface sampling).

use super::Span;

pub(super) const HEAD: &[Span] = &[
    (
        "event-handler",
        "cpu",
        "dispatch",
        &[("packages/stilra-wm/wm/src/run.rs", "run")],
    ),
    (
        "client-commit",
        "cpu",
        "client-commit",
        &[
            (
                "packages/stilra-wm/wm/src/handlers/surface/subsurface_commit.rs",
                "commit",
            ),
            ("packages/stilra-wm/wm/src/handlers/surface/shm.rs", "copy_damage"),
        ],
    ),
    (
        "commit-schedule",
        "cpu",
        "client-commit",
        &[(
            "packages/stilra-wm/wm/src/handlers/surface/commit_timing.rs",
            "schedule_commits",
        )],
    ),
    (
        "prepare-draw",
        "cpu",
        "scene",
        &[("packages/stilra-wm/wm/src/state/pass.rs", "before_draw")],
    ),
    (
        "wayland-flush",
        "cpu",
        "dispatch",
        &[("packages/stilra-wm/wm/src/state/pass.rs", "flush_wayland")],
    ),
    (
        "compose",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/render/entry.rs", "compose")],
    ),
    (
        "damage",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/render/gpu/mod.rs", "merge_dirty")],
    ),
    (
        "upload",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/render/gpu/compose.rs", "draw_scene")],
    ),
    (
        "blur",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/render/gpu/compose.rs", "draw_scene")],
    ),
    (
        "scale",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/state/scaled.rs", "finish_scaled_import")],
    ),
    (
        "icc",
        "cpu",
        "compose",
        &[("packages/stilra-wm/wm/src/render/gpu/color.rs", "upload")],
    ),
    (
        "record",
        "cpu",
        "compose",
        &[(
            "packages/stilra-wm/wm/src/render/gpu/compose.rs",
            "record_and_submit",
        )],
    ),
    (
        "submit",
        "cpu",
        "compose",
        &[(
            "packages/stilra-wm/wm/src/render/gpu/compose.rs",
            "record_and_submit",
        )],
    ),
    (
        "fence",
        "wait",
        "compose",
        &[
            ("packages/stilra-wm/wm/src/render/gpu/kms.rs", "kms_compose"),
            ("packages/stilra-wm/wm/src/render/gpu/mod.rs", "headless_compose"),
        ],
    ),
    (
        "frame-callbacks",
        "cpu",
        "frame-callbacks",
        &[("packages/stilra-wm/wm/src/state/frame_callbacks.rs", "callbacks")],
    ),
    (
        "presentation-feedback",
        "cpu",
        "flip",
        &[("packages/stilra-wm/wm/src/backend/kms/timing.rs", "complete")],
    ),
    (
        "surface-scene",
        "cpu",
        "scene",
        &[("packages/stilra-wm/wm/src/render/gpu/scene/draw.rs", "draw")],
    ),
    (
        "surface-import",
        "cpu",
        "surface-import",
        &[("packages/stilra-wm/wm/src/render/gpu/dmabuf.rs", "sample")],
    ),
    (
        "surface-cpu-conversion",
        "cpu",
        "surface-import",
        &[(
            "packages/stilra-wm/wm/src/handlers/surface/linux_dmabuf_yuv.rs",
            "import_yuv",
        )],
    ),
    (
        "surface-resample",
        "cpu",
        "surface-import",
        &[("packages/stilra-wm/wm-profile-probe/src/surfaces.rs", "resample")],
    ),
    (
        "surface-readback",
        "cpu",
        "surface-import",
        &[(
            "packages/stilra-wm/wm/src/handlers/surface/linux_dmabuf_import.rs",
            "profile_readback",
        )],
    ),
];
