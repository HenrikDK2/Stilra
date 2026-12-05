//! `wp_alpha_modifier_v1`: a per-surface opacity multiplier.
//!
//! The factor follows the buffer commit and multiplies rule and animation opacity.
use super::*;
use wayland_protocols::wp::alpha_modifier::v1::server::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as manager,
};

/// Multiplier meaning "no change": the full 32-bit range.
pub const OPAQUE: u32 = u32::MAX;

use crate::state::Surface;
use stilra_sys::opacity::{self, Backdrop};

impl Surface {
    pub(crate) fn full_opacity(&self) -> bool {
        self.effects.opacity == 100 && self.alpha_modifier.current() == OPAQUE
    }
}

/// Keep the SIMD percentage path for clients without a multiplier.
pub(crate) fn blend(
    dest: &mut [[u8; 4]],
    source: &[[u8; 4]],
    backdrop: Backdrop<'_>,
    percent: u8,
    factor: u32,
    alpha: bool,
) {
    if factor == OPAQUE {
        opacity::blend(dest, source, backdrop, percent, alpha);
        return;
    }

    let strength = f64::from(factor) * f64::from(percent) / (100.0 * f64::from(OPAQUE));

    for (index, (target, pixel)) in dest.iter_mut().zip(source).enumerate() {
        let inverse = 1.0
            - strength
                * if alpha {
                    f64::from(pixel[3]) / 255.0
                } else {
                    1.0
                };

        for channel in 0..3 {
            let under = match backdrop {
                Backdrop::Frame => f64::from(target[channel]),
                Backdrop::Solid(color) => f64::from(color[channel]),
                Backdrop::Rows(first, next, weight) => {
                    let first = f64::from(first[index][channel]);
                    let next = f64::from(next[index][channel]);
                    first + (next - first) * (f64::from(weight) / 256.0)
                }
            };

            target[channel] =
                (f64::from(pixel[channel]) * strength + under * inverse).round() as u8;
        }

        target[3] = 255;
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpAlphaModifierV1, _>(1, ());
}

global!(manager::WpAlphaModifierV1);

requests!(
    manager::WpAlphaModifierV1,
    (),
    |state, object, req, _data, init| {
        if let manager::Request::GetSurface { id, surface } = req {
            init.init(id, surface.clone());

            if let Some(surface) = state.surface_mut(&surface)
                && !surface.alpha_modifier.claim()
            {
                object.post_error(
                    manager::Error::AlreadyConstructed,
                    "surface already has an alpha modifier",
                );
            }
        }
    }
);

requests!(
    modifier::WpAlphaModifierSurfaceV1,
    wl_surface::WlSurface,
    |state, object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            if matches!(req, modifier::Request::SetMultiplier { .. }) {
                object.post_error(modifier::Error::NoSurface, "the surface has been destroyed");
            }

            return;
        };

        match req {
            modifier::Request::SetMultiplier { factor } => {
                surface.alpha_modifier.pending = Some(factor);
            }
            modifier::Request::Destroy => surface.alpha_modifier.release(OPAQUE),
            _ => {}
        }
    }
);
