use crate::handlers::*;
use crate::{
    state::Surface,
    trace::{Event, Trace},
};

pub use repr::{AlphaMode, ChromaLocation, Coefficients, Range};
use std::fmt;
use wayland_protocols::wp::color_representation::v1::server::{
    wp_color_representation_manager_v1 as manager, wp_color_representation_surface_v1 as repr,
};

use wl_surface::WlSurface;

const ALPHA_MODES: [AlphaMode; 2] = [AlphaMode::PremultipliedElectrical, AlphaMode::Straight];
const COEFFICIENTS: [Coefficients; 4] = [
    Coefficients::Identity,
    Coefficients::Bt601,
    Coefficients::Bt709,
    Coefficients::Bt2020,
];
const RANGES: [Range; 2] = [Range::Full, Range::Limited];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SurfaceRepresentation {
    pub alpha_mode: AlphaMode,
    pub coefficients: Coefficients,
    pub range: Range,
    pub chroma_location: Option<ChromaLocation>,
}

impl Default for SurfaceRepresentation {
    fn default() -> Self {
        Self {
            alpha_mode: AlphaMode::PremultipliedElectrical,
            coefficients: Coefficients::Identity,
            range: Range::Full,
            chroma_location: None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PendingRepresentation {
    alpha_mode: Option<AlphaMode>,
    coefficients_and_range: Option<(Coefficients, Range)>,
    chroma_location: Option<Option<ChromaLocation>>,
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

        if let Some(location) = self.chroma_location {
            base.chroma_location = location;
        }

        base
    }
}

#[derive(Default)]
pub struct RepresentationState {
    object: Option<repr::WpColorRepresentationSurfaceV1>,
    pub(crate) pending: Option<PendingRepresentation>,
    pub(crate) cached: Option<SurfaceRepresentation>,
    current: SurfaceRepresentation,
}

pub fn register(d: &DisplayHandle) {
    d.create_global::<State, manager::WpColorRepresentationManagerV1, _>(1, ());
}

global!(manager::WpColorRepresentationManagerV1, |_s, obj| {
    for mode in ALPHA_MODES {
        obj.supported_alpha_mode(mode);
    }

    for coefficients in COEFFICIENTS {
        for range in RANGES {
            obj.supported_coefficients_and_ranges(coefficients, range);
        }
    }

    obj.done();
});

requests!(
    manager::WpColorRepresentationManagerV1,
    (),
    |s, obj, req, _data, init| {
        if let manager::Request::GetSurface { id, surface } = req {
            let representation = init.init(id, surface.clone());

            if let Some(w) = s.surface_mut(&surface) {
                let state = w.representation.get_or_insert_with(Default::default);

                if state.object.is_some() {
                    obj.post_error(
                        manager::Error::SurfaceExists,
                        "surface already has a color representation object",
                    );
                } else {
                    state.object = Some(representation);
                }
            }
        }
    }
);

requests!(
    repr::WpColorRepresentationSurfaceV1,
    WlSurface,
    |s, obj, req, wl, _init| {
        #[expect(
            clippy::items_after_statements,
            reason = "quality backlog: move local items"
        )]
        {
            let Some(state) = s
                .surface_mut(wl)
                .filter(|surface| surface.obj.is_alive())
                .and_then(|surface| surface.representation.as_mut())
                .filter(|state| state.object.as_ref() == Some(obj))
            else {
                if !matches!(req, repr::Request::Destroy) {
                    obj.post_error(repr::Error::Inert, "surface destroyed");
                }

                return;
            };

            let mut pending = state.pending.unwrap_or_default();
            use repr::Request::*;

            match req {
                SetAlphaMode {
                    alpha_mode: WEnum::Value(mode),
                } if ALPHA_MODES.contains(&mode) => {
                    pending.alpha_mode = Some(mode);
                }
                SetAlphaMode { .. } => {
                    obj.post_error(repr::Error::AlphaMode, "unsupported alpha mode");
                    return;
                }
                SetCoefficientsAndRange {
                    coefficients: WEnum::Value(coefficients),
                    range: WEnum::Value(range),
                } if COEFFICIENTS.contains(&coefficients) && RANGES.contains(&range) => {
                    pending.coefficients_and_range = Some((coefficients, range));
                }
                SetCoefficientsAndRange { .. } => {
                    obj.post_error(
                        repr::Error::Coefficients,
                        "unsupported coefficients and range",
                    );
                    return;
                }
                SetChromaLocation {
                    chroma_location: WEnum::Value(location),
                } => {
                    pending.chroma_location = Some(Some(location));
                }
                SetChromaLocation { .. } => {
                    obj.post_error(repr::Error::ChromaLocation, "invalid chroma location");
                    return;
                }
                Destroy => {
                    state.object = None;
                    let defaults = SurfaceRepresentation::default();
                    pending = PendingRepresentation {
                        alpha_mode: Some(defaults.alpha_mode),
                        coefficients_and_range: Some((defaults.coefficients, defaults.range)),
                        chroma_location: Some(defaults.chroma_location),
                    };
                }
                _ => return,
            }

            state.pending = Some(pending);
        }
    }
);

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

impl State {
    #[expect(
        dead_code,
        reason = "quality backlog: Buffer interpretation entry point."
    )]
    pub fn surface_representation(&self, surface: &Surface) -> SurfaceRepresentation {
        surface
            .representation
            .as_ref()
            .map_or_else(SurfaceRepresentation::default, |state| state.current)
    }
}

impl Surface {
    /// The next commit shows an RGB buffer (shm, or a dma-buf in a packed RGB format).
    pub fn next_buffer_is_rgb(&self) -> bool {
        let yuv = |buffer: &wayland_server::protocol::wl_buffer::WlBuffer| {
            buffer
                .data::<super::linux_dmabuf::Image>()
                .is_some_and(|image| image.yuv.is_some())
        };

        let attached = self
            .pending
            .as_ref()
            .or_else(|| self.sub.as_ref().and_then(|sub| sub.buffer.as_ref()));

        match attached {
            Some(Some(buffer)) => !yuv(buffer),
            Some(None) => false,
            None => self.has_committed_buffer && !self.dma.current.as_ref().is_some_and(yuv),
        }
    }

    pub fn validate_representation(&self, has_rgb: bool) -> bool {
        if has_rgb && let Some(state) = &self.representation {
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
        let Some(state) = &mut self.representation else {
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
            self.representation = None;
        }

        changed
    }
}

pub struct RepresentationChange(u32, SurfaceRepresentation);

impl fmt::Display for RepresentationChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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
            f,
            "color-repr surface={id} alpha={alpha} coeffs={coefficients} range={range}"
        )
    }
}
