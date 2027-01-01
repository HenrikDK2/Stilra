//! The way up to `window_management`'s arrange for the layers below it.

use crate::State;

/// Arrange functions the compositor hands to `State::new`, so none can be left unset.
/// Called at focus changes and capture stops only, never per motion event.
pub struct ArrangeHooks {
    /// A full arrange.
    pub full: fn(&mut State),
    /// The focus-only update; `false` if a full arrange is required.
    pub focus: fn(&mut State, Option<u32>, u32) -> bool,
}
