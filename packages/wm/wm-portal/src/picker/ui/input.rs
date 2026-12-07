//! Input events in toolkit-neutral form.

/// A pressed key after keymap lookup.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub sym: u32,
    pub text: Option<char>,
    pub mods: stilra_wlclient::KeyMods,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    Pointer,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Move(i32, i32),
    Down(i32, i32),
    Up(i32, i32),
    /// Vertical scroll in pixels, positive down.
    Scroll(i32),
    Leave,
}

impl Pointer {
    pub fn feedback<K: Copy + Eq>(
        self,
        feedback: &mut stilra_ui::interact::PointerFeedback<K>,
        hit: impl FnOnce(i32, i32) -> Option<K>,
    ) -> (bool, Option<K>) {
        use stilra_ui::interact::PointerHit;

        let now = stilra_wlclient::monotonic_ns();

        match self {
            Self::Move(x, y) => (feedback.track(hit(x, y), now), None),
            Self::Leave => (feedback.track(None, now), None),
            Self::Down(x, y) | Self::Up(x, y) => {
                let target = hit(x, y).map_or(PointerHit::None, PointerHit::Action);
                feedback.button(target, matches!(self, Self::Down(..)), now)
            }
            Self::Scroll(_) => (false, None),
        }
    }
}
