//! Effects data lives in `wm-effects`; this module re-exports it at the old
//! paths and keeps the glue that reads `State` and `Surface`.
use crate::commit::hints::HintsSurfaceOps as _;
use crate::state::window::WindowSurface as _;
pub(crate) mod animated;

use crate::render::animated::Placement;
use crate::render::outline::Outline;
use crate::state::State;
use crate::state::Surface;

use wm_core::config::Effects;
use wm_core::layout::Rect;
pub use wm_effects::Geometry;
pub use wm_effects::GeometryMode;
pub use wm_effects::Grid;
pub use wm_effects::History;
pub use wm_effects::REGION_RADIUS;
pub use wm_effects::Region;

/// The paint order of `State`'s surfaces.
pub type Scene<'a> = wm_effects::Scene<'a, Surface, wm_core::focus::Desktop>;

pub(crate) use wm_surface_model::look::Backdrop;

/// Effects behaviour of the surface.
pub trait EffectsSurface: Sized {
    /// A size change can expose an unfilled edge or change whether a region
    /// covers the whole buffer without changing the region itself.
    fn effect_format_changed(&self, _: (bool, i32, i32)) -> bool;
    fn wallpaper_source(&self) -> bool;
    fn client_backdrop(&self, owner: &Self) -> Backdrop;
    fn region_backdrop(&self, app: Option<&str>, layer: Option<&str>, child: bool) -> Backdrop;
    /// Output-space rectangle around the blur region, clipped to the surface.
    /// Blur samples clamp into it, so what lies beside the region never
    /// changes what is blurred inside it.
    fn blur_bounds(&self) -> Option<Rect>;
    fn blur_limited(&self) -> bool;
    /// Output-space parts of `area` behind which the backdrop is blurred.
    fn blur_pieces(&self, area: Rect) -> impl Iterator<Item = Rect> + '_;
    /// What this surface contributes to the backdrops above it.
    fn effect_geometry(&self, mode: GeometryMode) -> Option<Geometry>;
}

impl EffectsSurface for Surface {
    fn effect_format_changed(&self, (alpha, w, h): (bool, i32, i32)) -> bool {
        alpha != self.image.alpha
            || (self.material.force_opaque || self.blur_limited())
                && (w, h) != (self.image.w, self.image.h)
    }

    fn wallpaper_source(&self) -> bool {
        self.order.layer == -2
            && self.layer_shell.namespace == "wallpaper"
            && self.mapped
            && self.material.effects.blur == 0
            && self.material.effects.frost == 0
    }

    fn client_backdrop(&self, owner: &Self) -> Backdrop {
        let app = owner
            .window
            .toplevel
            .as_ref()
            .and(owner.window.app_id.as_deref());
        let layer = owner
            .layer_shell
            .role
            .as_ref()
            .map(|_| owner.layer_shell.namespace.as_str());
        self.region_backdrop(app, layer, self.id != owner.id)
    }

    fn region_backdrop(&self, app: Option<&str>, layer: Option<&str>, child: bool) -> Backdrop {
        if layer == Some("panel") {
            return Backdrop::Smooth;
        }
        if !matches!(app, Some("files" | "stilra-task-manager")) {
            return Backdrop::Scene;
        }
        if child {
            return Backdrop::Smooth;
        }

        let buffer = self.buffer_rect();
        if self.blur_pieces(buffer).any(|piece| piece == buffer) {
            Backdrop::Window
        } else {
            Backdrop::Scene
        }
    }

    #[inline]
    fn blur_bounds(&self) -> Option<Rect> {
        self.material.blur.bounds_at(self.buffer_rect())
    }

    #[inline]
    fn blur_limited(&self) -> bool {
        self.material.blur.limited()
    }

    #[inline]
    fn blur_pieces(&self, area: Rect) -> impl Iterator<Item = Rect> + '_ {
        self.material.blur.pieces_at(self.buffer_rect(), area)
    }

    fn effect_geometry(&self, mode: GeometryMode) -> Option<Geometry> {
        // Vulkan samples animated placements. Software backdrop sampling uses
        // layout geometry, even while the output paints animated windows.
        let visible_outline = self.decoration.border && self.outline_color(false)[3] != 0;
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
            border: self.decoration.border,
            opaque: self.material.force_opaque,
            animation_opacity,
            alpha_modifier: self.hints.alpha_modifier.current(),
            blur_serial: self.blur_limited().then_some(self.material.blur.serial),
            outline,
            effects: self.material.effects,
        })
    }
}

/// Effects behaviour of the compositor.
pub trait EffectsState {
    fn resolve_effects(&mut self);
}

impl EffectsState for State {
    fn resolve_effects(&mut self) {
        let mut enabled = false;
        let parents = crate::state::SurfaceIndex::build(&self.surfaces);

        for i in 0..self.surfaces.len() {
            let surface = &self.surfaces[i];

            if surface.rect.is_none() {
                continue;
            }

            let owner = &self.surfaces[parents.root(&self.surfaces, i)];

            let window = owner.window.toplevel.is_some() || owner.x.window.is_some();
            let fullscreen = window && self.model.fullscreen(owner.id);

            let mut effects = if window && !fullscreen {
                owner.material.settings
            } else {
                Effects::default()
            };
            // A window rule that blurs the whole window outranks the region.
            let limited = !fullscreen
                && surface.material.blur.is_set()
                && effects.blur == 0
                && effects.frost == 0;

            let backdrop = if limited {
                effects.blur = REGION_RADIUS;
                surface.client_backdrop(owner)
            } else {
                Backdrop::Scene
            };

            let surface = &mut self.surfaces[i];
            surface.material.blur.set_limited(limited);
            if surface.material.backdrop != backdrop {
                surface.material.backdrop = backdrop;
                // The app ID can change without a new buffer or blur region.
                surface.material.blur.serial = surface.material.blur.serial.wrapping_add(1);
                self.dirty.add(surface.rect.unwrap());
            }

            if surface.material.effects != effects || surface.material.force_opaque != fullscreen {
                self.dirty.add(surface.rect.unwrap());
            }

            surface.material.effects = effects;
            surface.material.force_opaque = fullscreen;
            enabled |= !surface.full_opacity()
                || surface.image.alpha && (effects.blur > 0 || effects.frost > 0)
                || fullscreen
                    && (surface.image.alpha
                        || surface.buffer_rect().clip(surface.content()) != surface.content());
        }

        self.render.effects_enabled = enabled;
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn complete_application_windows_fade_the_live_backdrop_as_a_group() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[0];
    surface.image.w = 100;
    surface.image.h = 80;
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 100, 80));
    surface
        .material
        .blur
        .apply(&region, wm_output::scale::Scale::ONE);

    for id in ["files", "stilra-task-manager"] {
        assert_eq!(
            surface.region_backdrop(Some(id), None, false),
            Backdrop::Window
        );
        assert_eq!(
            surface.region_backdrop(Some(id), None, true),
            Backdrop::Smooth
        );
    }
    assert_eq!(
        surface.region_backdrop(Some("other"), None, false),
        Backdrop::Scene
    );
    assert_eq!(
        surface.region_backdrop(None, Some("panel"), false),
        Backdrop::Smooth
    );
    assert_eq!(
        surface.region_backdrop(None, Some("other"), true),
        Backdrop::Scene
    );

    surface.image.w += 1;
    assert_eq!(
        surface.region_backdrop(Some("files"), None, false),
        Backdrop::Scene
    );
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn smooth_surfaces_share_the_live_scene_but_only_windows_fade_as_a_group() {
    for mode in [Backdrop::Scene, Backdrop::Smooth, Backdrop::Window] {
        assert_eq!(mode.smooth(), mode != Backdrop::Scene);
        assert_eq!(mode.full_window(), mode == Backdrop::Window);
    }
}
