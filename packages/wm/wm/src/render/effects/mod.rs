mod area;
pub use area::{BackgroundBlur, REGION_RADIUS};
mod geometry;
pub(crate) use geometry::GeometryMode;
pub use geometry::History;
mod sample;
mod scene;
mod tile;
pub use scene::Scene;
mod region;
pub use region::Region;
mod backdrop;
mod blur;
pub(crate) use blur::FrameBlur;
pub use blur::Grid;
mod cache;
mod frost;
use crate::state::State;
pub use cache::Cache;
pub(crate) use cache::TOKEN as PREWARM_TOKEN;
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

            let window = owner.top.is_some() || owner.x.window.is_some();
            let fullscreen = window && self.model.fullscreen(owner.id);

            let mut effects = if window && !fullscreen {
                owner.settings
            } else {
                Effects::default()
            };
            let surface = &mut self.surfaces[i];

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
            enabled |= !surface.full_opacity()
                || surface.alpha && (effects.blur > 0 || effects.frost > 0)
                || fullscreen
                    && (surface.alpha
                        || surface.buffer_rect().clip(surface.content()) != surface.content());
        }

        if self.effects_enabled && !enabled {
            self.backdrop.reset();
        }

        self.effects_enabled = enabled;
    }
}

pub fn solid_effect_row(
    s: &crate::state::Surface,
    y: usize,
    dest: &mut [u8],
    background: Option<[u8; 4]>,
) -> bool {
    if !s.alpha || (s.full_opacity() && !s.force_opaque) {
        return false;
    }

    let Some(mut color) = s.solid_rows[y] else {
        return false;
    };

    let dest = dest.as_chunks_mut::<4>().0;

    if s.force_opaque && s.full_opacity() {
        color[3] = 255;
        dest.fill(color);
    } else {
        let source = [color; blur::TILE as usize];

        let under = background.map_or(
            stilra_sys::opacity::Backdrop::Frame,
            stilra_sys::opacity::Backdrop::Solid,
        );

        for part in dest.chunks_mut(source.len()) {
            crate::handlers::alpha_modifier::blend(
                part,
                &source[..part.len()],
                under,
                s.effects.opacity,
                s.alpha_modifier.current(),
                !s.force_opaque,
            );
        }
    }

    true
}
