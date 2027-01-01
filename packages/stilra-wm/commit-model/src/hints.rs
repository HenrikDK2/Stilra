//! What a client says about tearing and transparency. Each hint follows the commit boundaries
//! of the surface's buffer.

/// `wp_alpha_modifier_v1` multiplier meaning "no change": the full 32-bit range.
pub const OPAQUE: u32 = u32::MAX;

/// Whether the client wants its frames shown without waiting for the display.
#[derive(Default)]
pub struct Tearing {
    pub active: bool,
    pub pending: Option<bool>,
    pub cached: Option<bool>,
    pub current: bool,
}

impl Tearing {
    /// The client has a tearing-control object and so decides by itself.
    #[inline]
    pub fn requested(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<bool> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }
}
