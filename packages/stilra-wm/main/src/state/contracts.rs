//! Behaviour of `State` that `commit`, `render`, `capture` and `window_management` call. The
//! trait is declared here, below them, and implemented by the handler that owns it.

use crate::state::Output;
use crate::state::State;
use crate::trace::Event;
use stilra_input::Event as Input;
use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_v2 as method_object, zwp_input_popup_surface_v2 as popup_object,
};
use wayland_server::Resource;
use wayland_server::protocol::{wl_pointer, wl_surface};
use wayland_server::{DataInit, New};
use wm_core::layout::Rect;
use wm_ops_base::idle::blank::IdleBlankState as _;

/// Where real pointer motion takes the pointer once constraints apply.
pub enum Motion {
    /// The pointer moves to this position (confined surfaces clamp it).
    To(f64, f64),
    /// A lock holds the pointer in place; only relative motion was sent.
    Held,
}

/// What lower layers ask of `handlers` (seat/input_lock); implemented there.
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

    /// Applies pointer constraints to real motion towards `(x, y)` and sends the motion
    /// delta to relative pointers of the client under the pointer.
    fn constrain_motion(
        &mut self,
        time: u32,
        position: (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) -> Motion;
}

/// What lower layers ask of `handlers` (seat/input_method/popup); implemented there.
pub trait InputMethodPopupState: Sized {
    fn ime_popup(
        &mut self,
        init: &mut DataInit<'_, Self>,
        method: &method_object::ZwpInputMethodV2,
        id: New<popup_object::ZwpInputPopupSurfaceV2>,
        surface: wl_surface::WlSurface,
    );

    /// Places every popup by the active text field's cursor, or hides it.
    fn position_input_popups(&mut self);
}

/// What lower layers ask of `handlers` (seat/cursor_shape); implemented there.
pub trait SeatCursorShapeState: Sized {
    /// Show `shape` and record it; the next frame draws the new image.
    fn set_cursor_shape(&mut self, shape: u32);

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    fn cursor_cleanup(&mut self);

    fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool;
}

/// What lower layers ask of `handlers` (session/session_lock/surface); implemented there.
pub trait SessionLockSurfaceState: Sized {
    /// Surface id of the mapped lock surface that takes keyboard focus while locked: the one on
    /// the primary output, where the password field is, or any until that one is there.
    fn lock_surface_id(&self) -> Option<u32>;
}

impl SessionLockSurfaceState for State {
    /// Surface id of the mapped lock surface that takes keyboard focus while locked: the one on
    /// the primary output, where the password field is, or any until that one is there.
    #[inline]
    fn lock_surface_id(&self) -> Option<u32> {
        let primary = self.displays.monitors.primary(&self.outputs);
        let primary = self.outputs.get(primary).map(|output| output.id);
        let shown = self.surfaces.iter().filter(|s| s.mapped).filter_map(|s| {
            let lock = s.lock.as_ref()?;
            let output = lock.output(&self.session.lock, &self.outputs)?;
            Some((s.id, output.id))
        });

        shown
            .min_by_key(|&(_, output)| Some(output) != primary)
            .map(|(id, _)| id)
    }
}

/// What lower layers ask of `handlers` (output/globals); implemented there.
pub trait OutputGlobalsState: Sized {
    fn output_by_id(&self, id: u32) -> Option<&Output>;
}

impl OutputGlobalsState for State {
    #[inline]
    fn output_by_id(&self, id: u32) -> Option<&Output> {
        self.outputs.iter().find(|output| output.id == id)
    }
}

/// What lower layers ask of `handlers` (session/session_lock/presented); implemented there.
pub trait SessionLockPresentedState: Sized {
    /// The compositor showed the locked scene: owner may unlock and `D` may follow.
    fn lock_presented(&self) -> bool;

    /// The frame about to be composed is `seq + 1`.
    fn lock_composing(&mut self);

    /// The display shows frame `sequence` on the outputs it was drawn for.
    fn lock_frame_shown(&mut self, sequence: u64);
}

impl SessionLockPresentedState for State {
    /// The compositor showed the locked scene: owner may unlock and `D` may follow.
    #[inline]
    fn lock_presented(&self) -> bool {
        self.session.lock.locked() && self.session.lock.presentation.shown
    }

    /// The frame about to be composed is `seq + 1`.
    #[inline]
    fn lock_composing(&mut self) {
        if !self.session.lock.locked() || self.session.lock.presentation.shown {
            return;
        }

        let frame = self.clock.seq.wrapping_add(1);

        for output in self.outputs.iter().map(|output| output.id) {
            let presentation = &mut self.session.lock.presentation;
            // perf-ok: small fixed list (one entry per output).
            let known = presentation.seen.contains(&output)
                || presentation.frames.iter().any(|(id, _)| *id == output);

            if !known && self.views.draws(output) {
                presentation.frames.push((output, frame));
            }
        }
    }

    /// The display shows frame `sequence` on the outputs it was drawn for.
    fn lock_frame_shown(&mut self, sequence: u64) {
        self.black_frame_shown(sequence);

        if !self.session.lock.locked() || self.session.lock.presentation.shown {
            return;
        }

        let views = &self.views;
        let presentation = &mut self.session.lock.presentation;
        presentation.frames.retain(|&(output, frame)| {
            let landed = sequence >= frame && views.draws(output);

            if landed {
                presentation.seen.push(output);
            }

            !landed
        });
        let hidden = |output: &crate::state::Output| {
            // perf-ok: small fixed list (one entry per output).
            self.session.lock.presentation.seen.contains(&output.id)
                || self.output_may_sleep(output.id)
        };

        if !self.outputs.iter().all(hidden) {
            return;
        }

        confirm_lock(self, sequence);
    }
}

/// Marks the locked scene shown and answers the waiting owner.
pub(crate) fn confirm_lock(state: &mut State, sequence: u64) {
    let presentation = &mut state.session.lock.presentation;
    presentation.shown = true;
    state
        .trace
        .push(Event::Number("session-lock-shown", sequence));
    if let Some(object) = presentation.waiting.take()
        && state.session.lock.owns(&object)
        && object.is_alive()
    {
        object.locked();
    }
}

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

/// What lower layers ask of `handlers` (seat/pointer_gestures); implemented there.
pub trait SeatPointerGesturesState: Sized {
    fn gesture_event(&mut self, device: usize, time: u32, raw_time: u64, event: Input);

    fn cancel_device_swipe(&mut self, device: usize, time: u32);

    fn cancel_workspace_swipe(&mut self);
}

/// What `input` asks of `window_management` (arrange); implemented there.
pub(crate) trait ArrangeRequestState {
    /// A full arrange.
    fn request_arrange(&mut self);

    /// The focus-only update; `false` if a full arrange is required.
    fn request_focus_arrange(&mut self, old: Option<u32>, new: u32) -> bool;
}

/// What surface cleanup asks of `handlers` (shell/xdg_foreign); implemented there.
pub(crate) trait ForeignLinkState {
    /// Invalidate dead handles before cleanup removes their surfaces.
    fn cleanup_foreign_links(&mut self);
}

/// What device removal and reset ask of event delivery (input_devices/apply); implemented there.
pub(crate) trait DeviceApplyStateParent {
    fn apply_input(&mut self, id: usize, time: u32, raw_time: u64, event: Input, monotonic: bool);
}
