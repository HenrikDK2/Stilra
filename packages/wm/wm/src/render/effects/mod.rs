mod area;
pub use area::{BackgroundBlur, REGION_RADIUS};
mod geometry;
pub(crate) use geometry::GeometryMode;
pub use geometry::History;
mod scene;
pub use scene::Scene;
mod region;
pub use region::Region;
mod blur;
use crate::state::State;
pub use blur::Grid;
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

        self.render.effects_enabled = enabled;
    }
}
