//! The state of an SDR white easing to a panel brightness request. No `State`.

/// Time the white takes to move to the requested value.
pub const EASE_NS: u64 = 300_000_000;

pub struct Ease {
    pub from: f64,
    pub to: f64,
    pub start_ns: u64,
    /// `EASE_NS` over the configured animation speed.
    pub duration_ns: u64,
    /// Whole nits last handed to the renderer; `None` before the first step.
    pub shown: Option<u16>,
    /// The panel brightness request that drives this ease: its percentage is stored at the end.
    pub brightness: u8,
}

#[derive(Default)]
pub struct WhiteEase {
    pub ease: Option<Ease>,
    /// White to put into MaxFALL once the ease ended.
    pub signal: Option<u16>,
}

impl WhiteEase {
    #[must_use]
    pub fn active(&self) -> bool {
        self.ease.is_some()
    }
}
