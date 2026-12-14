//! Effects data lives in `wm-effects`; this module re-exports it at the old
//! paths and keeps the glue that reads `State` and `Surface`.
use crate::{
    render::{animated::Placement, outline::Outline},
    state::{State, Surface},
};

use wm_core::{config::Effects, layout::Rect};
pub use wm_effects::{
    BackgroundBlur, Geometry, GeometryMode, Grid, History, REGION_RADIUS, Region, Stacked,
};

/// The paint order of `State`'s surfaces.
pub type Scene<'a> = wm_effects::Scene<'a, Surface>;

impl Stacked for Surface {
    #[inline]
    fn stack(&self) -> i8 {
        self.stack
    }

    #[inline]
    fn stack_root(&self) -> Option<u32> {
        self.stack_root
    }

    #[inline]
    fn lift(&self) -> u8 {
        self.lift
    }
}

impl Surface {
    /// Output-space rectangle around the blur region, clipped to the surface.
    /// Blur samples clamp into it, so what lies beside the region never
    /// changes what is blurred inside it.
    pub fn blur_bounds(&self) -> Option<Rect> {
        self.blur.bounds_at(self.buffer_rect())
    }

    pub fn blur_limited(&self) -> bool {
        self.blur.limited()
    }

    /// Output-space parts of `area` behind which the backdrop is blurred.
    pub fn blur_pieces(&self, area: Rect) -> impl Iterator<Item = Rect> + '_ {
        self.blur.pieces_at(self.buffer_rect(), area)
    }

    /// What this surface contributes to the backdrops above it.
    pub fn effect_geometry(&self, mode: GeometryMode) -> Option<Geometry> {
        // Vulkan samples animated placements. Software backdrop sampling uses
        // layout geometry, even while the output paints animated windows.
        let visible_outline = self.border && self.outline_color(false)[3] != 0;
        let (tile, buffer, animation_opacity, outline) = match (mode, self.visual) {
            (GeometryMode::Animated, Some(visual)) => {
                let placement = Placement::of(self)?;
                let shape = if visible_outline {
                    placement.outline.shape()
                } else {
                    [0; 5]
                };
                (placement.tile, placement.image, visual.opacity, shape)
            }
            _ => {
                let tile = self.rect?;
                let shape = if visible_outline {
                    Outline::for_surface(self, tile).shape()
                } else {
                    [0; 5]
                };
                (tile, self.buffer_rect(), 100, shape)
            }
        };

        Some(Geometry {
            id: self.id,
            tile,
            buffer,
            border: self.border,
            opaque: self.force_opaque,
            animation_opacity,
            alpha_modifier: self.alpha_modifier.current(),
            blur_serial: self.blur_limited().then_some(self.blur.serial),
            outline,
            effects: self.effects,
        })
    }
}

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
