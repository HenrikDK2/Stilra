//! Pointer locks and confinement applied to real motion.

use crate::input::pointer::PointerEventStateApi as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::state::State;
use crate::state::input_lock::ConstraintState as _;
use wayland_server::Resource;
use wm_core::layout::Rect;
use wm_seat_model::input_lock::Kind;

/// Where real pointer motion takes the pointer once constraints apply.
pub(crate) enum Motion {
    /// The pointer moves to this position (confined surfaces clamp it).
    To(f64, f64),
    /// A lock holds the pointer in place; only relative motion was sent.
    Held,
}

/// A confinement has no usable position when its content rectangle is empty.
pub(crate) fn confined_position(rect: Rect, (x, y): (f64, f64)) -> Option<(f64, f64)> {
    if rect.is_empty() {
        return None;
    }

    let left = f64::from(rect.x);
    let top = f64::from(rect.y);
    let right = left + f64::from(rect.w) - 1.0;
    let bottom = top + f64::from(rect.h) - 1.0;

    Some((x.clamp(left, right), y.clamp(top, bottom)))
}

pub(crate) trait ConstrainMotionState {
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

impl ConstrainMotionState for State {
    #[inline]
    fn constrain_motion(
        &mut self,
        time: u32,
        (x, y): (f64, f64),
        delta: (f64, f64),
        unaccelerated: (f64, f64),
    ) -> Motion {
        if !self.pointer.lock.has_pointer_hooks() {
            return Motion::To(x, y);
        }

        let over = self.constraint_target();
        self.pointer
            .lock
            .relative_motion(over.as_ref(), time, delta, unaccelerated);
        let content = self.sync_constraint_geometry(over.as_ref());

        let Some(kind) = self.pointer.lock.active_constraint() else {
            return Motion::To(x, y);
        };

        match kind {
            Kind::Locked => {
                // Relative events still need their pointer frame.
                self.flush_motion();

                for pointer in self.pointer_targets() {
                    if pointer.version() >= 5 {
                        pointer.frame()
                    }
                }

                Motion::Held
            }
            Kind::Confined => {
                let (x, y) = content
                    .and_then(|rect| confined_position(rect, (x, y)))
                    .unwrap_or((x, y));
                Motion::To(x, y)
            }
        }
    }
}
