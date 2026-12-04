//! Panel and theme blocks, read by the panel process; the compositor only validates them.

use super::{BlockKind, Diagnostic, Word};

const PANEL: &[&str] = &[
    "theme",
    "font",
    "mono",
    "clock",
    "week",
    "dock",
    "icon-theme",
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
    "success",
];

/// Returns where comment scanning starts on a line inside `block`.
/// Color values begin with `#`, so a leading `#` in a theme value or wallpaper color
/// is part of the value, not a comment.
pub(super) fn comment_start(source: &str, block: Option<BlockKind>) -> usize {
    let Some((key, raw)) = source.split_once('=') else {
        return 0;
    };

    let is_theme = block == Some(BlockKind::Theme);
    let is_wallpaper_color = block == Some(BlockKind::Wallpaper) && key.trim() == "color";

    if key.contains('#') || !(is_theme || is_wallpaper_color) {
        return 0;
    }

    let value = raw.trim_start();

    source.len() - value.len() + usize::from(value.starts_with('#'))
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
    } else if kind == BlockKind::Theme && !is_theme_color(value.text) {
        errors.push(value.error("Invalid theme color.", "#rrggbb or #rrggbbaa"));
    }
}

/// Accepts `#rrggbb` and `#rrggbbaa`.
fn is_theme_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|hex| {
        matches!(hex.len(), 6 | 8) && hex.bytes().all(|digit| digit.is_ascii_hexdigit())
    })
}
