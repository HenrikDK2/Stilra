use super::{Diagnostic, Word};

const PANEL: &[&str] = &["theme", "font", "mono", "clock", "week", "dock"];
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

pub(super) fn comment_start(source: &str, block: Option<&str>) -> usize {
    let Some((key, raw)) = source.split_once('=') else {
        return 0;
    };
    if key.contains('#')
        || !(block == Some("theme") || block == Some("wallpaper") && key.trim() == "color")
    {
        return 0;
    }
    let value = raw.trim_start();
    source.len() - value.len() + usize::from(value.starts_with('#'))
}

pub(super) fn setting(kind: &str, key: Word<'_>, value: Word<'_>, errors: &mut Vec<Diagnostic>) {
    let known = if kind == "panel" { PANEL } else { THEME };
    if !known.contains(&key.text) {
        eprintln!("Unknown {kind} setting '{}'.", key.text);
    } else if kind == "theme"
        && !value.text.strip_prefix('#').is_some_and(|hex| {
            matches!(hex.len(), 6 | 8) && hex.bytes().all(|digit| digit.is_ascii_hexdigit())
        })
    {
        errors.push(value.error("Invalid theme color.", "#rrggbb or #rrggbbaa"));
    }
}
