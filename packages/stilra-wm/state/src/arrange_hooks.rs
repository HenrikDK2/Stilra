//! The ways up into the compositor (`window_management`'s arrange, the issue report) for the
//! layers below it.

use crate::State;
use wayland_server::protocol::wl_output::WlOutput;

/// Functions the compositor hands to `State::new`, so none can be left unset.
/// Arranging runs at focus changes and capture stops only, never per motion event.
pub struct ArrangeHooks {
    /// A full arrange.
    pub full: fn(&mut State),
    /// The focus-only update; `false` if a full arrange is required.
    pub focus: fn(&mut State, Option<u32>, u32) -> bool,
    /// Moves keyboard focus to the window id an arrange picked: focus sits above arranging.
    pub change_focus: fn(&mut State, Option<u32>),
    /// The id in a `wl_output`'s user data, a type only the compositor declares.
    pub output_id: fn(&WlOutput) -> u32,
    /// The report key binding: the writer lives in the compositor, which packs the archive.
    pub issue_report: fn(&mut State),
    /// Test control lives in the compositor; both are called in `testing` builds only.
    pub test_flush: fn(&mut State),
    pub test_pending: fn(&State) -> bool,
}
