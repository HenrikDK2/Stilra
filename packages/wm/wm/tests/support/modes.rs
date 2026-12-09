//! Flow client modes that run their own protocol client instead of the
//! default solid-color window.
use super::*;

#[path = "shm_race_client.rs"]
mod shm_race_client;

/// Runs the self-contained client for `mode`; `None` for the default window modes.
pub(super) fn run(mode: &str) -> Option<Result<(), Box<dyn std::error::Error>>> {
    if mode.is_empty() || mode.ends_with(".AppImage") {
        return Some(icon_client::appimage_runtime());
    }

    if mode.starts_with("drm-lease-") {
        return Some(drm_lease_client::run(mode));
    }

    if mode.starts_with("shm-race-") {
        return Some(shm_race_client::run(mode));
    }

    if mode.starts_with("capture-") {
        return Some(capture_client::run(mode));
    }

    if mode == "cursor-session" {
        return Some(capture_cursor_client::run());
    }

    if mode.starts_with("screencopy-") {
        return Some(screencopy_client::run(mode));
    }

    if mode.starts_with("share-") {
        return Some(share_client::run(mode));
    }

    if mode.starts_with("policy-") {
        return Some(policy_client::run(mode));
    }

    if mode.starts_with("control-") {
        return Some(control_client::run(mode));
    }

    if mode.starts_with("foreign-") {
        return Some(foreign_client::run(mode));
    }

    if mode == "shared-window" {
        return Some(window_client::run());
    }

    if mode == "resize" {
        return Some(resize_client::run());
    }

    if mode == "open" {
        return Some(open_client::run());
    }

    if matches!(mode, "input" | "input-layer-child") {
        return Some(input_client::run(mode == "input-layer-child"));
    }

    if matches!(mode, "blur" | "kde-blur" | "dual-blur") {
        return Some(blur_client::run(mode));
    }

    if mode == "security-context" {
        return Some(security_client::run());
    }

    if mode == "bell-hook" {
        return Some(bell_client::hook());
    }

    if matches!(mode, "single-pixel" | "single-pixel-full") {
        return Some(single_pixel_client::run(mode == "single-pixel-full"));
    }

    if mode == "panel-color" {
        return Some(panel_color_client::run());
    }

    if mode == "panel" {
        return Some(panel_client::run());
    }

    if matches!(mode, "panel-float" | "panel-tile") {
        return Some(panel_client::set_mode(mode == "panel-float"));
    }

    if mode.starts_with("proto-") {
        return Some(protocols_client::run(mode));
    }

    if mode.starts_with("scale-") {
        return Some(scale_client::run(mode));
    }

    if mode.starts_with("color-") {
        return Some(color_client::run(mode));
    }

    None
}
