//! Names accepted in configuration: blocks, settings, and actions.

pub(super) const TOP_ACCEPTS_DEFAULT: &[&str] = &[
    "bell",
    "bell-flash",
    "panel",
    "notifications",
    "workspace-swipe",
    "keyboard-layouts",
    "keyboard-keymap",
];

/// Top-level settings of earlier releases whose feature is gone. They are ignored so an
/// old line (often generated from Nix settings) does not reject the whole config.
pub(super) const REMOVED_TOP: &[&str] = &["nested-host-key"];

pub(super) const TOP: &[&str] = &[
    "profile-auto-dump",
    "profile-session-max",
    "allow-tearing",
    "focus-follows-mouse",
    "focus-indicator",
    "focus-indicator-style",
    "workspace-swipe",
    "keyboard-layouts",
    "keyboard-keymap",
    "terminal",
    "launcher",
    "bell",
    "bell-flash",
    "layout",
    "keybinds",
    "app",
    "gaps",
    "wallpaper",
    "panel",
    "notifications",
    "theme",
    "window",
    "output",
    "files",
    "image-viewer",
    "screenshare",
    "animations",
    "input",
    "gestures",
];
pub(super) const BLOCK_NAMES: &[&str] = &[
    "layout",
    "app",
    "keybinds",
    "gaps",
    "wallpaper",
    "panel",
    "notifications",
    "theme",
    "window",
    "output",
    "files",
    "image-viewer",
    "screenshare",
    "animations",
    "input",
    "gestures",
    "idle",
];
pub(super) const LAYOUT: &[&str] = &["columns", "fill", "extra", "empty"];
pub(super) const INPUT: &[&str] = &[
    "accel",
    "speed",
    "natural-scroll",
    "tap",
    "tap-drag",
    "drag-lock",
    "thumb-detection",
    "click-method",
    "left-handed",
    "disable-while-typing",
    "scroll-method",
    "repeat-rate",
    "repeat-delay",
    "output",
];
pub(super) const SCREENSHARE_DIRECT: &[&str] = &["ask", "allow", "deny"];
pub(super) const EXCLUDE: &[&str] = &["app-id", "title", "layer", "mode"];
pub(super) const WINDOW: &[&str] = &["opacity", "blur", "frost", "tile-drag-key"];
pub(super) const IDLE: &[&str] = &[
    "dim",
    "lock",
    "screen-off",
    "suspend",
    "on-battery",
    "inhibit-fullscreen",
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
    "tile-slot",
    "share-direct",
    "panel-control",
    "share-dmabuf",
    "floating",
    "opacity",
    "blur",
    "frost",
];
pub(super) const ACTIONS: &[&str] = &[
    "profile-dump",
    "report",
    "terminal",
    "launcher",
    "focus",
    "move",
    "float",
    "fullscreen",
    "keyboard-layout",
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
