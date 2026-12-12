//! Input events in toolkit-neutral form.

/// A pressed key after keymap lookup.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub code: u32,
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
    /// One scroll frame, for `stilra_app::ScrollDriver`.
    Scroll(stilra_wlclient::PointerEvent),
    Leave,
}

impl Pointer {
    /// Direction of a scroll frame: 1 down, -1 up, 0 none, for lists that step by rows.
    pub fn scroll_step(self) -> i32 {
        match self {
            Self::Scroll(stilra_wlclient::PointerEvent::Scroll {
                vertical, notches, ..
            }) => {
                let amount = if notches.1 != 0.0 {
                    notches.1
                } else {
                    vertical
                };

                if amount > 0.0 {
                    1
                } else if amount < 0.0 {
                    -1
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    pub fn feedback<K: Copy + Eq>(
        self,
        feedback: &mut stilra_ui::interact::PointerFeedback<K>,
        hit: impl FnOnce(i32, i32) -> stilra_ui::interact::PointerHit<K>,
    ) -> (bool, Option<K>) {
        let now = stilra_wlclient::monotonic_ns();

        match self {
            Self::Move(x, y) => (feedback.track(hit(x, y).action(), now), None),
            Self::Leave => (feedback.track(None, now), None),
            Self::Down(x, y) | Self::Up(x, y) => {
                let target = hit(x, y);
                feedback.button(target, matches!(self, Self::Down(..)), now)
            }
            Self::Scroll(_) => (false, None),
        }
    }
}
