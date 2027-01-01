//! Behaviour of `State` this crate and the layers above it call: the traits declared and
//! implemented here, below their callers. `stilra-wm`'s `state::contracts` re-exports them.

use wayland_server::Resource;
use wayland_server::protocol::wl_pointer;
use wm_core_api::layout::Rect;
use wm_input::cursor::DEFAULT;
use wm_ops_base::idle::blank::IdleBlankState as _;
use wm_output::outputs::Output;
use wm_state::State;
use wm_trace_model::{Event, protocol::ProtocolEvent};

/// Cursor shape behaviour; implemented below.
pub trait SeatCursorShapeState: Sized {
    /// Show `shape` and record it; the next frame draws the new image.
    fn set_cursor_shape(&mut self, shape: u32);

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    fn cursor_cleanup(&mut self);

    fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool;

    /// Redraw for a new cursor image.
    fn cursor_image_changed(&mut self);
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
        let hidden = |output: &Output| {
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
pub fn confirm_lock(state: &mut State, sequence: u64) {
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

impl SeatCursorShapeState for State {
    /// Show `shape` and record it; the next frame draws the new image.
    #[inline]
    fn set_cursor_shape(&mut self, shape: u32) {
        if !self.pointer.cursor.set(shape) {
            return;
        }

        self.cursor_image_changed();
        let image = self.pointer.cursor.image();

        let event = ProtocolEvent::CursorShape {
            shape,
            size: (image.width, image.height),
            hotspot: image.hotspot,
        };

        self.trace.push(Event::Protocol(event));
    }

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    fn cursor_cleanup(&mut self) {
        if self
            .pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| !over.is_alive())
        {
            self.set_cursor_shape(DEFAULT);
        }
    }

    fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool {
        self.pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| over.id().same_client_as(&pointer.id()))
    }

    /// A new cursor image can move the cursor between its plane and composition:
    /// damage one pixel so the next frame replans (a no-op without the planner).
    #[inline]
    fn cursor_image_changed(&mut self) {
        if self.direct.planes.is_some() {
            self.dirty.add(Rect::new(0, 0, 1, 1));
        }
    }
}
