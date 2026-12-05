//! Names accepted in configuration: blocks, settings, and actions.

pub(super) const TOP: &[&str] = &[
    "allow-tearing",
    "focus-follows-mouse",
    "terminal",
    "launcher",
    "bell",
    "nested-host-key",
    "layout",
    "keybinds",
    "app",
    "gaps",
    "wallpaper",
    "panel",
    "theme",
    "window",
    "output",
    "files",
    "screenshare",
    "animations",
];
pub(super) const BLOCK_NAMES: &[&str] = &[
    "layout",
    "app",
    "keybinds",
    "gaps",
    "wallpaper",
    "panel",
    "theme",
    "window",
    "output",
    "files",
    "screenshare",
    "animations",
];
pub(super) const LAYOUT: &[&str] = &["columns", "fill", "extra", "empty"];
pub(super) const SCREENSHARE_DIRECT: &[&str] = &["ask", "allow", "deny"];
pub(super) const EXCLUDE: &[&str] = &["app-id", "title", "layer", "mode"];
pub(super) const WINDOW: &[&str] = &[
    "opacity",
    "blur",
    "frost",
    "outline-active",
    "outline-inactive",
];
pub(super) const ANIMATIONS: &[&str] = &[
    "enabled",
    "speed",
    "open",
    "close",
    "retile",
    "workspace",
    "focus",
];
pub(super) const APP: &[&str] = &[
    "global-keys",
    "exclusive-keys",
    "start",
    "delay",
    "workspace",
    "silent",
    "share-direct",
    "share-dmabuf",
    "floating",
    "opacity",
    "blur",
    "frost",
    "outline-active",
    "outline-inactive",
];
pub(super) const ACTIONS: &[&str] = &[
    "terminal",
    "launcher",
    "focus",
    "move",
    "float",
    "fullscreen",
    "layout",
    "workspace",
    "send",
    "close",
    "exit",
    "spawn",
    "share",
    "screenshot",
    "none",
];
