//! `wp_color_representation_v1` state of a surface: alpha mode, YUV coefficients and range.

use super::{Event, Resource, Surface, Trace};
use std::fmt;
use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1 as repr;
use wm_buffer::representation::{
    AlphaMode, ChromaLocation, Coefficients, Range, SurfaceRepresentation,
};
use wm_buffer::staged::Update;

#[derive(Clone, Copy, Default)]
pub(crate) struct PendingRepresentation {
    pub(crate) alpha_mode: Option<AlphaMode>,
    pub(crate) coefficients_and_range: Option<(Coefficients, Range)>,
    pub(crate) chroma_location: Update<ChromaLocation>,
}

impl PendingRepresentation {
    fn apply(self, mut base: SurfaceRepresentation) -> SurfaceRepresentation {
        if let Some(alpha) = self.alpha_mode {
            base.alpha_mode = alpha;
        }

        if let Some((coefficients, range)) = self.coefficients_and_range {
            base.coefficients = coefficients;
            base.range = range;
        }

        self.chroma_location.apply(&mut base.chroma_location);

        base
    }
}

#[derive(Default)]
pub struct RepresentationState {
    pub(crate) object: Option<repr::WpColorRepresentationSurfaceV1>,
    pub(crate) pending: Option<PendingRepresentation>,
    pub(crate) cached: Option<SurfaceRepresentation>,
    current: SurfaceRepresentation,
}

impl RepresentationState {
    /// The representation applied by the last commit.
    pub fn current(&self) -> SurfaceRepresentation {
        self.current
    }

    pub(crate) fn next(&self) -> SurfaceRepresentation {
        self.pending
            .unwrap_or_default()
            .apply(self.cached.unwrap_or(self.current))
    }

    pub fn cache(&mut self) {
        if let Some(next) = self.pending.take() {
            self.cached = Some(next.apply(self.cached.unwrap_or(self.current)));
        }
    }

    pub fn discard_cache(&mut self) {
        self.cached = None;
    }
}

impl Surface {
    /// The next commit shows an RGB buffer (shm, or a dma-buf in a packed RGB format).
    pub fn next_buffer_is_rgb(&self) -> bool {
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

    pub fn validate_representation(&self, has_rgb: bool) -> bool {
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

    /// Applies the pending or cached representation; true when it changed.
    pub fn apply_representation(&mut self, trace: &mut Trace) -> bool {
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

pub struct RepresentationChange(u32, SurfaceRepresentation);

impl fmt::Display for RepresentationChange {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(id, r) = self;

        let alpha = match r.alpha_mode {
            AlphaMode::PremultipliedElectrical => "premultiplied-electrical",
            AlphaMode::Straight => "straight",
            _ => unreachable!(),
        };

        let coefficients = match r.coefficients {
            Coefficients::Identity => "identity",
            Coefficients::Bt601 => "bt601",
            Coefficients::Bt709 => "bt709",
            Coefficients::Bt2020 => "bt2020",
            _ => unreachable!(),
        };

        let range = match r.range {
            Range::Full => "full",
            Range::Limited => "limited",
            _ => unreachable!(),
        };

        write!(
            out,
            "color-repr surface={id} alpha={alpha} coeffs={coefficients} range={range}"
        )
    }
}
