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

/// Only client-requested regions on native Stilra surfaces opt into a
/// specialized backdrop. Explicit window rules keep sampling the normal scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Backdrop {
    #[default]
    Scene,
    Smooth,
    Wallpaper,
}

impl Backdrop {
    pub(crate) fn smooth(self) -> bool {
        matches!(self, Self::Smooth | Self::Wallpaper)
    }

    pub(crate) fn wallpaper_only(self) -> bool {
        self == Self::Wallpaper
    }

    /// A desktop-tinted root ignores intervening windows and sees even
    /// occluded wallpaper damage. Live backdrops see only exposed changes.
    pub(crate) fn source_damage(self, wallpaper: bool, area: Rect, open: &[Rect]) -> Option<Rect> {
        if self.wallpaper_only() {
            wallpaper.then_some(area)
        } else {
            open.iter().copied().reduce(Rect::union)
        }
    }
}

impl Surface {
    /// A size change can expose an unfilled edge or change whether a region
    /// covers the whole buffer without changing the region itself.
    pub(crate) fn effect_format_changed(&self, (alpha, w, h): (bool, i32, i32)) -> bool {
        alpha != self.alpha
            || (self.force_opaque || self.blur_limited()) && (w, h) != (self.image_w, self.image_h)
    }

    pub(crate) fn wallpaper_source(&self) -> bool {
        self.stack == -2
            && self.layer_namespace == "wallpaper"
            && self.mapped
            && self.effects.blur == 0
            && self.effects.frost == 0
    }

    fn client_backdrop(&self, owner: &Self) -> Backdrop {
        let app = owner.top.as_ref().and(owner.app_id.as_deref());
        let layer = owner.layer.as_ref().map(|_| owner.layer_namespace.as_str());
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
            Backdrop::Wallpaper
        } else {
            Backdrop::Scene
        }
    }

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
            // A window rule that blurs the whole window outranks the region.
            let limited =
                !fullscreen && surface.blur.is_set() && effects.blur == 0 && effects.frost == 0;

            let backdrop = if limited {
                effects.blur = REGION_RADIUS;
                surface.client_backdrop(owner)
            } else {
                Backdrop::Scene
            };

            let surface = &mut self.surfaces[i];
            surface.blur.set_limited(limited);
            if surface.backdrop != backdrop {
                surface.backdrop = backdrop;
                // The app ID can change without a new buffer or blur region.
                surface.blur.serial = surface.blur.serial.wrapping_add(1);
                self.dirty.add(surface.rect.unwrap());
            }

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

#[test]
fn only_complete_application_windows_sample_the_wallpaper() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[0];
    surface.image_w = 100;
    surface.image_h = 80;
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 100, 80));
    surface.blur.apply(&region, wm_output::scale::Scale::ONE);

    for id in ["files", "stilra-task-manager"] {
        assert_eq!(
            surface.region_backdrop(Some(id), None, false),
            Backdrop::Wallpaper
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

    surface.image_w += 1;
    assert_eq!(
        surface.region_backdrop(Some("files"), None, false),
        Backdrop::Scene
    );
}

#[test]
fn source_selection_and_invalidation_agree_for_each_backdrop() {
    let changed = Rect::new(0, 0, 24, 16);
    let exposed = Rect::new(3, 5, 6, 8);
    for mode in [Backdrop::Scene, Backdrop::Smooth, Backdrop::Wallpaper] {
        assert_eq!(mode.smooth(), mode != Backdrop::Scene);
        let wallpaper = mode == Backdrop::Wallpaper;
        assert_eq!(mode.wallpaper_only(), wallpaper);
        assert_eq!(
            mode.source_damage(true, changed, &[]),
            wallpaper.then_some(changed)
        );
        assert_eq!(
            mode.source_damage(false, changed, &[exposed]),
            (!wallpaper).then_some(exposed)
        );
        assert_eq!(
            mode.source_damage(true, changed, &[exposed]),
            Some(if wallpaper { changed } else { exposed })
        );
    }
}
