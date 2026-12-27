//! Panel and theme blocks, read by the panel process; the compositor also consumes theme colors.

use super::{BlockKind, Diagnostic, Word};
use stilra_config::{Alpha, MonitorChoice, Theme, uncomment, uncomment_color_value};

const PANEL: &[&str] = &[
    "font",
    "mono",
    "clock",
    "week",
    "dock",
    "icon-theme",
    "tray",
    "tray-hidden",
    "tray-order",
    "mic-mute-sound",
    "enabled",
    "do-not-disturb",
    "outputs",
];

/// Returns `source` without its comment. Color values begin with `#`, so a leading
/// `#` in a theme value or wallpaper color is part of the value, not a comment.
pub(super) fn code(source: &str, block: Option<BlockKind>) -> &str {
    let is_color = match block {
        Some(BlockKind::Theme) => true,
        Some(BlockKind::Wallpaper) => source
            .split_once('=')
            .is_some_and(|(key, _)| key.trim() == "color"),
        _ => false,
    };

    if is_color {
        uncomment_color_value(source)
    } else {
        uncomment(source)
    }
}

/// Checks a panel or theme setting. Unknown names only warn, so a newer panel's
/// settings do not break the compositor's configuration.
pub(super) fn setting(
    kind: BlockKind,
    key: Word<'_>,
    value: Word<'_>,
    errors: &mut Vec<Diagnostic>,
) {
    let known = if kind == BlockKind::Panel {
        PANEL
    } else {
        Theme::KEYS
    };

    if !known.contains(&key.text) {
        stilra_log::warn!("config", "Unknown {} setting '{}'.", kind.name(), key.text);
    } else if kind == BlockKind::Panel && key.text == "outputs" {
        if let Err(message) = MonitorChoice::parse(value.text) {
            errors.push(value.error(message, "all, primary or monitors such as DP-1"));
        }
    } else if kind == BlockKind::Theme && value.text != "@default" {
        if key.text == "frost" {
            if !matches!(value.text, "on" | "off") {
                errors.push(value.unknown("a frost setting", &["on", "off"]));
            }
        } else if let Err(problem) = value.color("theme", Alpha::Optional) {
            errors.push(problem);
        }
    }
}
