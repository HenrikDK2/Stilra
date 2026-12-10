//! Scenario name lists of the areas (the module-level tuples of the Python suite).

pub const XWAYLAND_INPUT: [&str; 3] = [
    "mixed_xwayland",
    "xwayland_key_delivery",
    "xwayland_motion_delivery",
];
pub const MULTIMONITOR_RUN: [&str; 4] = ["cadence", "single_busy", "drag", "replug"];
pub const MULTIMONITOR: [&str; 4] = ["cadence", "drag", "replug", "single_busy"];
pub const FRAME_SCENARIOS: [&str; 4] = ["wallpaper", "editor_frames", "osd_frames", "lock_frames"];
pub const COMPONENTS: [&str; 6] = [
    "wallpaper",
    "editor_frames",
    "osd_frames",
    "lock_frames",
    "wallpaper_kernels",
    "mpris_events",
];
pub const COLOR: [&str; 4] = ["icc", "hdr_icc", "night_light", "uncorrected_color"];
pub const STARTUP: [&str; 5] = [
    "cold_start",
    "startup_timeline",
    "desktop_startup",
    "app_startup",
    "panel_startup",
];
pub const FLIP: [&str; 3] = ["key_to_flip", "cursor_to_flip", "click_to_flip"];

pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}
