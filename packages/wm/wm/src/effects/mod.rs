mod area;
pub use area::{BackgroundBlur, REGION_RADIUS};
mod geometry;
pub use geometry::History;
mod sample;
mod scene;
mod tile;
pub use scene::Scene;
mod region;
pub use region::Region;
mod backdrop;
mod blur;
pub use blur::Grid;
mod cache;
mod frost;
use crate::state::State;
pub use cache::Cache;
use wm_core::config::Effects;

impl State {
    pub fn resolve_effects(&mut self) {
        let mut enabled = false;

        for i in 0..self.surfaces.len() {
            let surface = &self.surfaces[i];

            if surface.rect.is_none() {
                continue;
            }

            let mut owner = surface;

            for _ in 0..self.surfaces.len() {
                let parent = owner
                    .sub
                    .as_ref()
                    .map(|s| &s.parent)
                    .or_else(|| owner.popup.as_ref().map(|p| &p.parent));
                let Some(next) =
                    parent.and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj))
                else {
                    break;
                };
                owner = next;
            }

            let window = owner.top.is_some() || owner.xwindow.is_some();
            let fullscreen = window && self.model.fullscreen(owner.id);

            let mut effects = if window && !fullscreen {
                owner.settings
            } else {
                Effects::default()
            };
            let surface = &mut self.surfaces[i];

            // The client's own multiplier (`wp_alpha_modifier_v1`) stacks on the rule's.
            effects.opacity = (u16::from(effects.opacity)
                * u16::from(crate::handlers::alpha_modifier::percent(
                    &surface.alpha_modifier,
                ))
                / 100) as u8;

            // A window rule that blurs the whole window outranks the region.
            let limited =
                !fullscreen && surface.blur.is_set() && effects.blur == 0 && effects.frost == 0;

            if limited {
                effects.blur = REGION_RADIUS;
            }

            surface.blur.set_limited(limited);

            if surface.effects != effects || surface.force_opaque != fullscreen {
                self.dirty.add(surface.rect.unwrap());
            }

            surface.effects = effects;
            surface.force_opaque = fullscreen;
            enabled |= effects.opacity < 100
                || surface.alpha && (effects.blur > 0 || effects.frost > 0)
                || fullscreen
                    && (surface.alpha
                        || surface.buffer_rect().clip(surface.content()) != surface.content());
        }

        if self.effects_enabled && !enabled {
            self.backdrop = Cache::default();
        }

        self.effects_enabled = enabled;
    }
}

pub fn solid_effect_row(
    s: &crate::state::Surface,
    y: usize,
    dest: &mut [u8],
    background: bool,
) -> bool {
    if !s.alpha || (s.effects.opacity == 100 && !s.force_opaque) {
        return false;
    }

    let Some(mut color) = s.solid_rows[y] else {
        return false;
    };

    let dest = dest.as_chunks_mut::<4>().0;

    if s.force_opaque {
        color[3] = 255;
        dest.fill(color);
    } else {
        let source = [color; blur::TILE as usize];

        let under = if background {
            stilra_sys::opacity::Backdrop::Solid([30, 24, 21, 255])
        } else {
            stilra_sys::opacity::Backdrop::Frame
        };

        for part in dest.chunks_mut(source.len()) {
            stilra_sys::opacity::blend(part, &source[..part.len()], under, s.effects.opacity, true);
        }
    }

    true
}
