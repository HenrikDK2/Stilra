//! `wp_color_representation_v1`: stages a surface's representation (`commit/representation.rs`).
use crate::user_data::Data;
use wayland_protocols::wp::color_representation::v1::server::{
    wp_color_representation_manager_v1 as manager, wp_color_representation_surface_v1 as repr,
};
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, Resource, WEnum};
use wl_surface::WlSurface;
use wm_buffer::{
    representation::{AlphaMode, Coefficients, Range, SurfaceRepresentation},
    staged::Update,
};
use wm_commit::representation::PendingRepresentation;
use wm_state::State;

const ALPHA_MODES: [AlphaMode; 2] = [AlphaMode::PremultipliedElectrical, AlphaMode::Straight];

const COEFFICIENTS: [Coefficients; 4] = [
    Coefficients::Identity,
    Coefficients::Bt601,
    Coefficients::Bt709,
    Coefficients::Bt2020,
];

const RANGES: [Range; 2] = [Range::Full, Range::Limited];

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpColorRepresentationManagerV1, _>(1, Data(()));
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
    Data<()>,
    |s, obj, req, _data, init| {
        if let manager::Request::GetSurface { id, surface } = req {
            let representation = init.init(id, Data(surface.clone()));

            if let Some(w) = s.surface_mut(&surface) {
                let state = w.hints.representation.get_or_insert_with(Default::default);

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
    Data<WlSurface>,
    |s, obj, req, wl, _init| {
        use repr::Request::*;

        let Some(state) = s
            .surface_mut(wl)
            .filter(|surface| surface.obj.is_alive())
            .and_then(|surface| surface.hints.representation.as_mut())
            .filter(|state| state.object.as_ref() == Some(obj))
        else {
            if !matches!(req, repr::Request::Destroy) {
                obj.post_error(repr::Error::Inert, "surface destroyed");
            }

            return;
        };

        let mut pending = state.pending.unwrap_or_default();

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
                pending.chroma_location = Update::Set(location);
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
                    chroma_location: Update::Clear,
                };
            }
            _ => return,
        }

        state.pending = Some(pending);
    }
);
