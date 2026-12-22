//! The lines a login tells in the log.

use super::MS;
use wm_session::report::sign_in;

/// Why the first frame stopped waiting for a wallpaper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    NotWaited,
    Wallpaper,
    TimedOut,
}

/// Why the greeter's compositor stopped keeping its last frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HoldEnd {
    TimedOut,
    SessionEnded,
}

/// One line of the log. It carries numbers, flags and fixed words only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    HoldStarted,
    HoldEnded {
        reason: HoldEnd,
        held_ms: u64,
    },
    /// The display handoff copied a frame composed this long after the greeter
    /// disconnected; before it if negative.
    Handoff {
        output: u32,
        login_screen: bool,
        after_disconnect_ms: Option<i64>,
    },
    FirstFrame {
        output: u32,
        wallpaper: bool,
        waited_ms: u64,
        wait: Wait,
        black: bool,
        /// The greeter's picture stayed on this monitor until this frame.
        kept_picture: bool,
        /// The wallpaper's first map after this frame; negative before it.
        map_after_commit_ms: Option<i64>,
    },
    PlainBackground {
        output: u32,
        waited_ms: u64,
    },
    WallpaperReplacedPlain {
        output: u32,
        plain_ms: u64,
        /// The wallpaper's first map after the first frame of this monitor.
        map_after_commit_ms: Option<i64>,
    },
    /// The wallpaper came after a first frame that the fade from black covered.
    WallpaperAfterBlack {
        output: u32,
        /// The wallpaper's first map after the first frame of this monitor.
        map_after_commit_ms: Option<i64>,
    },
    WallpaperMissing {
        output: u32,
        plain_ms: u64,
    },
}

impl Note {
    pub(in crate::render::animation::login) fn hold_ended(
        reason: HoldEnd,
        since: u64,
        now: u64,
    ) -> Self {
        Self::HoldEnded {
            reason,
            held_ms: now.saturating_sub(since) / MS,
        }
    }

    /// Whether it tells of a plain frame.
    pub(crate) fn warns(self) -> bool {
        matches!(
            self,
            Self::PlainBackground { .. }
                | Self::Handoff {
                    login_screen: false,
                    ..
                }
        )
    }

    pub(super) fn log(self) {
        let level = if self.warns() {
            stilra_log::Level::Warn
        } else {
            stilra_log::Level::Info
        };

        match self {
            Self::HoldStarted => stilra_log::event!(level, "kms", "login exit hold started"),
            Self::HoldEnded { reason, held_ms } => stilra_log::event!(
                level,
                "kms",
                reason = reason,
                held_ms = held_ms,
                "login exit hold ended"
            ),
            Self::Handoff {
                output,
                login_screen,
                after_disconnect_ms,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                login_screen = login_screen,
                after_disconnect_ms = after_disconnect_ms,
                "login handoff frame"
            ),
            Self::FirstFrame {
                output,
                wallpaper,
                waited_ms,
                wait,
                black,
                kept_picture,
                map_after_commit_ms,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                wallpaper = wallpaper,
                waited_ms = waited_ms,
                wait = wait,
                black = black,
                kept_picture = kept_picture,
                map_after_commit_ms = map_after_commit_ms,
                "{}",
                match (wallpaper, black) {
                    (true, _) => sign_in::FIRST_WALLPAPER,
                    (false, true) => sign_in::FIRST_BLACK,
                    (false, false) => sign_in::FIRST_PLAIN,
                }
            ),
            Self::PlainBackground { output, waited_ms } => stilra_log::event!(
                level,
                "kms",
                output = output,
                waited_ms = waited_ms,
                "{}",
                sign_in::PLAIN
            ),
            Self::WallpaperReplacedPlain {
                output,
                plain_ms,
                map_after_commit_ms,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                plain_ms = plain_ms,
                map_after_commit_ms = map_after_commit_ms,
                "{}",
                sign_in::REPLACED
            ),
            Self::WallpaperAfterBlack {
                output,
                map_after_commit_ms,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                map_after_commit_ms = map_after_commit_ms,
                "{}",
                sign_in::AFTER_BLACK
            ),
            Self::WallpaperMissing { output, plain_ms } => stilra_log::event!(
                level,
                "kms",
                output = output,
                plain_ms = plain_ms,
                "{}",
                sign_in::MISSING
            ),
        }
    }
}
