//! Cursor images for the KMS cursor plane and the software cursor.
//!
//! The plane alternates between two buffers of the device cursor size
//! (`DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 when the driver
//! reports none): a shape change writes the hidden one and the next flip shows
//! it. Pointer motion only moves the plane. An image larger than the buffers
//! leaves the plane; the software cursor draws it until a smaller one shows.

mod color;
mod plane;

use super::Head;
use crate::backend::kms::scanout::fake_cursor::kms_cursor_rect;
pub(super) use color::ColorFacts;
pub(super) use plane::{Pointer, target_of};
use wm_input::cursor::Cursor;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::FlipState;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::LEGACY_SIZE;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::MAX_CURSOR_SIZE;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::commit_plane_visibility;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::sanitize_cursor_size;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::cursor::validate_pitch;
pub(super) use wm_scanout_model::cursor::{CursorPlane, plane};

impl Head<'_> {
    /// A new cursor image redraws like a pointer move.
    pub(super) fn note_cursor_image(&mut self, cursor: &Cursor) {
        if cursor.generation() != self.pointer.generation {
            self.pointer.generation = cursor.generation();
            self.pointer.moved |= !self.pointer.away;
        }
    }

    /// Whether the software cursor draws the pointer this frame: no plane, or an
    /// image larger than the plane buffers. A switch between plane and software
    /// repaints both scanout buffers whole: the sprite is baked into them.
    pub(super) fn cursor_in_software(&mut self, state: &mut crate::state::State) -> bool {
        state
            .diagnostics
            .capture
            .set_cursor_plane(self.pointer.plane.is_some());

        let Some(plane) = &self.pointer.plane else {
            return true;
        };

        // On an HDR output the plane shows a sprite pre-encoded with the frame
        // transform (`CursorImages::update`). Where that cannot match (switch off, mixed
        // SDR output, ICC grid) the frame draws the pointer, in the GPU light pass
        // (`render/gpu/cursor.rs`) or, composing on the CPU, as PQ codes. This only
        // says the pointer is not on the plane; it never forces a CPU compose.
        let size = (plane.images.size().0 as i32, plane.images.size().1 as i32);
        let cursor_refused = cursor_plane_refused(state, size);
        let software = state.diagnostics.capture.software_cursor()
            || cursor_refused
            || !plane.fits(&state.pointer.cursor)
            || !ColorFacts::allowed(state);

        if software == plane.visible && !self.pointer.away {
            for buffer in &mut self.buffers {
                buffer.damage.fill();
            }
        }

        software
    }
}

/// A null client cursor is one transparent pixel. Its position alone
/// does not change the output, but capture can still need that position.
pub(super) fn cursor_motion_needs_frame(state: &crate::State) -> bool {
    !state
        .pointer
        .cursor
        .source
        .as_ref()
        .is_some_and(|source| source.surface.is_none())
        || state.pointer.cursor.image().pixels.as_slice() != [0]
        || state.capture.active()
        || state.diagnostics.capture.software_cursor()
}

fn cursor_plane_refused(state: &mut crate::state::State, plane_size: (i32, i32)) -> bool {
    let rect = kms_cursor_rect(state, plane_size);
    let generation = state.pointer.cursor.generation();
    state
        .direct
        .planes
        .as_mut()
        .is_some_and(|planner| planner.sync_cursor_refusal(generation, rect))
}

#[cfg(feature = "unit-tests")]
mod tests;
