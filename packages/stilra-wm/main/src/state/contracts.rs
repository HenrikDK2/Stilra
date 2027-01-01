//! Behaviour of `State` that `commit`, `render`, `capture` and `window_management` call. The
//! trait is declared here, below them; the module named on each trait implements it.

use crate::state::State;
use wm_core::layout::Rect;

/// Shortcut inhibition and constraint upkeep; implemented in `state/input_lock`.
pub trait SeatInputLockState: Sized {
    /// Keyboard focus changed: synchronize inhibitors and pointer constraints.
    fn input_lock_focus(&mut self);

    /// The focused surface asked for every key, compositor shortcuts included,
    /// or the session is locked and only the lock client may see keys.
    /// Whether only a client's inhibitor (not the greeter or a session lock) holds the shortcuts
    /// back, so the actions that survive it (`Action::survives_inhibitor`) still run.
    fn inhibitor_only(&self) -> bool;

    /// Whether a mapped overlay-layer surface currently holds exclusive keyboard focus
    /// (such as a Polkit authentication prompt).
    fn exclusive_overlay(&self) -> bool;

    fn shortcuts_inhibited(&self) -> bool;

    /// Geometry and focus have settled, or a new constraint was requested.
    fn input_lock_geometry(&mut self);

    /// The pointer left its surface: deactivate that surface's lock or confinement.
    fn input_lock_pointer_left(&mut self);
}

/// Input method popup placement; implemented in `state/input_popups`.
pub trait InputMethodPopupState {
    /// Places every popup by the active text field's cursor, or hides it.
    fn position_input_popups(&mut self);
}

pub use wm_render::contracts::{
    OutputGlobalsState, SeatCursorShapeState, SessionLockPresentedState, SessionLockSurfaceState,
};

/// What lower layers ask of `handlers` (session/system_bell); implemented there.
pub trait SessionSystemBellState: Sized {
    fn bell_flash_rect(&self) -> Option<Rect>;
}

impl SessionSystemBellState for State {
    #[inline]
    fn bell_flash_rect(&self) -> Option<Rect> {
        let id = self.overlays.bell.output?;
        self.outputs
            .iter()
            .find(|output| output.id == id)
            .map(|output| output.canvas)
    }
}

/// Workspace swipe cancellation; implemented in `state/workspace_swipe`.
pub trait SeatPointerGesturesState {
    fn cancel_workspace_swipe(&mut self);
}

/// What `input` and `panel_capture` ask of `window_management` (arrange), through
/// `State::arranger`.
pub(crate) trait ArrangeRequestState {
    /// A full arrange.
    fn request_arrange(&mut self);

    /// The focus-only update; `false` if a full arrange is required.
    fn request_focus_arrange(&mut self, old: Option<u32>, new: u32) -> bool;
}

impl ArrangeRequestState for State {
    #[inline]
    fn request_arrange(&mut self) {
        (self.arranger.full)(self);
    }

    #[inline]
    fn request_focus_arrange(&mut self, old: Option<u32>, new: u32) -> bool {
        (self.arranger.focus)(self, old, new)
    }
}

/// The end of `xdg_foreign` parenting, asked by surface cleanup and `handlers`
/// (shell/xdg_foreign); implemented in `state/foreign_links`.
pub(crate) trait ForeignLinkState {
    /// Invalidate dead handles before cleanup removes their surfaces.
    fn cleanup_foreign_links(&mut self);

    /// Withdraws the export `handle`: imports go inert and children lose the parent.
    fn unexport(&mut self, handle: &str);

    fn clear_foreign_children(
        &mut self,
        children: Vec<wayland_server::protocol::wl_surface::WlSurface>,
    );
}
