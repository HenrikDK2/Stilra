//! `wp_color_representation_v1` state of a surface: alpha mode, YUV coefficients and range.

use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1 as repr;
use wayland_server::Resource;
use wm_buffer::{
    representation::{Coefficients, SurfaceRepresentation},
    staged::Update,
};
use wm_state::Surface;
pub use wm_trace_model::RepresentationChange;
use wm_trace_model::{Event, Trace};

pub use wm_commit_model::representation::PendingRepresentation;

/// `Surface` operations of this module.
pub trait RepresentationSurfaceOps {
    /// The next commit shows an RGB buffer (shm, or a dma-buf in a packed RGB format).
    fn next_buffer_is_rgb(&self) -> bool;

    fn validate_representation(&self, has_rgb: bool) -> bool;

    /// Applies the pending or cached representation; true when it changed.
    fn apply_representation(&mut self, trace: &mut Trace) -> bool;
}

impl RepresentationSurfaceOps for Surface {
    fn next_buffer_is_rgb(&self) -> bool {
        let yuv = |buffer: &wayland_server::protocol::wl_buffer::WlBuffer| {
            buffer
                .data::<wm_buffer::dmabuf::Image>()
                .is_some_and(|image| image.yuv.is_some())
        };

        let attached = self
            .staged
            .buffer
            .or_cached(self.sub.as_ref().map(|sub| &sub.buffer));

        match attached {
            Update::Set(buffer) => !yuv(buffer),
            Update::Clear => false,
            Update::Preserve => self.image.committed && !self.dma.current.as_ref().is_some_and(yuv),
        }
    }

    fn validate_representation(&self, has_rgb: bool) -> bool {
        if has_rgb && let Some(state) = &self.hints.representation {
            let next = state.next();

            if let Some(object) = &state.object
                && (next.coefficients != Coefficients::Identity || next.chroma_location.is_some())
            {
                object.post_error(
                    repr::Error::PixelFormat,
                    "color representation is incompatible with RGB",
                );
                return false;
            }
        }

        true
    }

    fn apply_representation(&mut self, trace: &mut Trace) -> bool {
        let Some(state) = &mut self.hints.representation else {
            return false;
        };

        let next = if self.sub.is_some() {
            state.cached.take()
        } else {
            state.pending.take().map(|next| next.apply(state.current))
        };

        let changed = next.is_some_and(|next| next != state.current);

        if let Some(next) = next
            && changed
        {
            state.current = next;
            trace.push(Event::ColorRepresentation(RepresentationChange(
                self.id, next,
            )));
        }

        if state.object.is_none()
            && state.pending.is_none()
            && state.cached.is_none()
            && state.current == SurfaceRepresentation::default()
        {
            self.hints.representation = None;
        }

        changed
    }
}
