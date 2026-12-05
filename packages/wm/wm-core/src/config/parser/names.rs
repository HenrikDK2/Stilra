//! Names accepted in configuration: blocks, settings, and actions.

pub(super) const TOP_ACCEPTS_DEFAULT: &[&str] = &[
    "bell",
    "panel",
    "workspace-swipe",
    "keyboard-layouts",
    "keyboard-keymap",
];

pub(super) const TOP: &[&str] = &[
    "allow-tearing",
    "focus-follows-mouse",
    "workspace-swipe",
    "keyboard-layouts",
    "keyboard-keymap",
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
    "input",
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
    "input",
    "idle",
];
pub(super) const LAYOUT: &[&str] = &["columns", "fill", "extra", "empty"];
pub(super) const INPUT: &[&str] = &[
    "accel",
    "speed",
    "natural-scroll",
    "tap",
    "left-handed",
    "disable-while-typing",
    "scroll-method",
    "repeat-rate",
    "repeat-delay",
    "output",
];
pub(super) const SCREENSHARE_DIRECT: &[&str] = &["ask", "allow", "deny"];
pub(super) const EXCLUDE: &[&str] = &["app-id", "title", "layer", "mode"];
pub(super) const WINDOW: &[&str] = &[
    "opacity",
    "blur",
    "frost",
    "outline-active",
    "outline-inactive",
    "tile-drag-key",
];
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
