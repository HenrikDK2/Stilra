mod geometry;
mod sample;
mod scene;
mod tile;
pub use scene::Scene;
mod region;
pub use region::Region;
mod blur;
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
            let effects = if window && !fullscreen {
                owner.settings
            } else {
                Effects::default()
            };
            let surface = &mut self.surfaces[i];
            if surface.effects != effects || surface.force_opaque != fullscreen {
                self.dirty.add(surface.rect.unwrap());
            }
            surface.effects = effects;
            surface.force_opaque = fullscreen;
            enabled |= effects.opacity < 100
                || surface.alpha && (effects.blur > 0 || effects.frost > 0)
                || fullscreen && surface.alpha;
        }
        if self.effects_enabled && !enabled {
            self.backdrop = Cache::default();
        }
        self.effects_enabled = enabled;
    }
}

pub fn blend(dest: &mut [[u8; 4]], src: &[[u8; 4]], opacity: u8, alpha: bool) {
    let factor = (u32::from(opacity) * 255 + 50) / 100;
    for (out, pixel) in dest.iter_mut().zip(src) {
        let a = if alpha { u32::from(pixel[3]) } else { 255 };
        let inverse = 255 - (a * factor + 127) / 255;
        for i in 0..3 {
            out[i] = ((u32::from(pixel[i]) * factor + u32::from(out[i]) * inverse + 127) / 255)
                .min(255) as u8;
        }
        out[3] = 255;
    }
}
