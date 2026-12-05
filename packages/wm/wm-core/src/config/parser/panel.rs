//! Panel and theme blocks, read by the panel process; the compositor only validates them.

use super::{BlockKind, Diagnostic, Word};
use stilra_config::{Alpha, uncomment, uncomment_color_value};

const PANEL: &[&str] = &[
    "theme",
    "font",
    "mono",
    "clock",
    "week",
    "dock",
    "icon-theme",
    "enabled",
];
const THEME: &[&str] = &[
    "accent",
    "accent-ink",
    "accent-text",
    "accent-soft",
    "text-1",
    "text-2",
    "text-3",
    "glass",
    "popover",
    "card",
    "hover",
    "separator",
    "border",
    "highlight",
    "shadow",
    "focus",
    "ws-empty",
    "ws-occupied",
    "ws-active",
    "toggle-off",
    "slider-track",
    "badge",
    "danger",
    "rec",
    "on-rec",
    "success",
];

/// Returns `source` without its comment. Color values begin with `#`, so a leading
/// `#` in a theme value or wallpaper color is part of the value, not a comment.
pub(super) fn code(source: &str, block: Option<BlockKind>) -> &str {
    let is_color = match block {
        Some(BlockKind::Theme) => true,
        Some(BlockKind::Wallpaper) => source
            .split_once('=')
            .is_some_and(|(key, _)| key.trim() == "color"),
        Some(BlockKind::Window | BlockKind::App) => source
            .split_once('=')
            .is_some_and(|(key, _)| key.trim().starts_with("outline-")),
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
        THEME
    };

    if !known.contains(&key.text) {
        eprintln!("Unknown {} setting '{}'.", kind.name(), key.text);
    } else if kind == BlockKind::Theme
        && value.text != "@default"
        && let Err(problem) = value.color("theme", Alpha::Optional)
    {
        errors.push(problem);
    }
}
