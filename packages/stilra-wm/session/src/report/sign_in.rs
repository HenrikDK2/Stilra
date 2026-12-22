//! The desktop's sign-in outcomes, as fixed log messages without data. Issue
//! reports keep these messages and redact their fields. The greeter's own lines
//! never reach a report.

pub const FIRST_WALLPAPER: &str = "login first frame with wallpaper";
pub const FIRST_PLAIN: &str = "login first frame on plain background";
pub const FIRST_BLACK: &str = "login first frame black";
pub const PLAIN: &str = "login plain background";
pub const REPLACED: &str = "login wallpaper replaced plain background";
pub const AFTER_BLACK: &str = "login wallpaper arrived during black fade";
pub const MISSING: &str = "login wallpaper still missing";

pub(super) const ALL: [&str; 7] = [
    FIRST_WALLPAPER,
    FIRST_PLAIN,
    FIRST_BLACK,
    PLAIN,
    REPLACED,
    AFTER_BLACK,
    MISSING,
];
