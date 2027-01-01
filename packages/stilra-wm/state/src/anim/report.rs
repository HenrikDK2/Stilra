//! What a login put on screen, kept per monitor so it is told once.

pub use wm_view_model::login_note::{HoldEnd, Note, Wait};

pub const MS: u64 = 1_000_000;
/// A monitor first drawn later than this after the desktop starts is no part of
/// its login.
pub const WINDOW_NS: u64 = 10_000 * MS;
/// A wallpaper still missing after this long is no longer looked for.
pub const GIVE_UP_NS: u64 = 60_000 * MS;

/// The last composed frame of a monitor of the greeter's compositor.
pub struct Composed {
    pub output: u32,
    pub at: u64,
    pub login_screen: bool,
}

/// A monitor of the desktop whose login is being told.
pub struct Watch {
    pub output: u32,
    /// When its first frame was committed.
    pub first_at: u64,
    pub plain_since: Option<u64>,
    pub done: bool,
}

/// Holds one entry per monitor, made with its first frame.
#[derive(Default)]
pub struct Report {
    /// When the desktop first revealed itself.
    pub started: Option<u64>,
    pub wait: Option<Wait>,
    pub composed: Vec<Composed>,
    pub watches: Vec<Watch>,
    /// Wallpaper surfaces and when each first mapped.
    pub mapped: Vec<(u32, u64)>,
    #[cfg(feature = "unit-tests")]
    pub notes: Vec<Note>,
}
