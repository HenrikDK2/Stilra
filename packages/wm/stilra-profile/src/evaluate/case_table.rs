//! The corpus cases and the diagnosis each must produce (`CASES` of `scripts/profile/cases.py`).

use super::cases;
use super::corpus::Trace;

/// The optional `extra` expectations of a case.
pub(super) struct Extra {
    pub episode: Option<&'static str>,
    pub app_id: Option<&'static str>,
    pub pid: Option<i64>,
}

/// name -> builder, rule that must rank first, entry fragment, culprit surface, extras.
pub(super) struct Case {
    pub name: &'static str,
    pub build: fn() -> Trace,
    pub rule: Option<&'static str>,
    pub entry: Option<&'static str>,
    pub surface: Option<i64>,
    pub extra: Extra,
}

const NO_EXTRA: Extra = Extra {
    episode: None,
    app_id: None,
    pid: None,
};

/// A case without extras.
const fn case(
    name: &'static str,
    build: fn() -> Trace,
    rule: Option<&'static str>,
    entry: Option<&'static str>,
    surface: Option<i64>,
) -> Case {
    Case {
        name,
        build,
        rule,
        entry,
        surface,
        extra: NO_EXTRA,
    }
}

pub(super) const CASES: &[Case] = &[
    Case {
        name: "shm-focus-switch",
        build: cases::firefox_shm_focus_switch,
        rule: Some("main-thread-copy"),
        entry: Some("handlers/surface/shm.rs::copy_damage"),
        surface: Some(49),
        extra: Extra {
            episode: Some("focus switching (keyboard)"),
            app_id: Some("firefox"),
            pid: Some(5490),
        },
    },
    case(
        "full-upload",
        cases::full_upload,
        Some("full-upload"),
        Some("wm-gpu/src/lib.rs::upload_damage"),
        Some(7),
    ),
    case(
        "commit-storm",
        cases::commit_storm,
        Some("commit-storm"),
        Some("handlers/surface/subsurface_commit.rs::commit"),
        Some(12),
    ),
    case(
        "idle-wakeups",
        cases::idle_wakeups,
        Some("idle-wakeups"),
        Some("render/night_light.rs"),
        None,
    ),
    case(
        "frame-callback-rate",
        cases::frame_callbacks,
        Some("frame-callback-rate"),
        Some("state/frame_callbacks.rs::callbacks"),
        None,
    ),
    case(
        "duplicate-copy",
        cases::duplicate_copy,
        Some("duplicate-copy"),
        Some("wm-gpu/src/lib.rs::upload_damage"),
        None,
    ),
    case(
        "memory-growth",
        cases::memory_growth,
        Some("memory-growth"),
        None,
        None,
    ),
    case(
        "memory-growth-profiler",
        cases::memory_growth_profiler,
        None,
        None,
        None,
    ),
    case(
        "process-cpu-split",
        cases::process_cpu_split,
        Some("process-cpu"),
        None,
        None,
    ),
    case(
        "overdraw",
        cases::overdraw,
        Some("overdraw"),
        Some("render/gpu/mod.rs::merge_dirty"),
        None,
    ),
    case(
        "compose-blur",
        cases::compose_blur,
        Some("compose-cost"),
        Some("render/gpu/compose.rs::draw_scene"),
        None,
    ),
    case(
        "profiler-overhead",
        cases::profiler_overhead,
        Some("profiler-overhead"),
        None,
        None,
    ),
    case(
        "no-change-frames",
        cases::no_change_frames,
        Some("no-change-frames"),
        Some("backend/kms/pacing.rs"),
        None,
    ),
    case("fence-wait", cases::fence_wait_only, None, None, None),
    case("clean-typing", cases::clean_typing, None, None, None),
];
