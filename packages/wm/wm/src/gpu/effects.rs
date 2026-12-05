//! Backdrop blur and frost on the Vulkan renderer.
//!
//! Like effects/cache, a filtered surface rebuilds its backdrop from the
//! surfaces below it, never from the output it draws into. All backdrops of
//! a frame are recorded before its paint pass begins; lower filtered surfaces
//! that show through a backdrop get their own backdrops first.
use super::scene::{self, area, visible};
use crate::effects::{Grid, History, Scene};
use crate::state::{State, Surface};
use std::collections::HashMap;
use std::io::{Error, Result};
use stilra_sys::vk::{BlurSpec, Blurred, Uploads};
use wm_core::layout::Rect;

/// Blurred backdrops of one frame, by surface id and output rect.
pub(super) type Backdrops = HashMap<(u32, [i32; 4]), Blurred>;

pub(super) fn key(surface: &Surface, rect: Rect) -> (u32, [i32; 4]) {
    (surface.id, [rect.x, rect.y, rect.w, rect.h])
}

/// Whether `surface` shows a filtered backdrop: an opaque surface at full
/// opacity hides it.
pub(super) fn filtered(effects_enabled: bool, surface: &Surface) -> bool {
    effects_enabled
        && surface.rect.is_some()
        && (surface.effects.blur != 0 || surface.effects.frost != 0)
        && (surface.alpha || surface.effects.opacity < 100)
}

/// Output rects of `clip` behind which `surface` shows its filtered backdrop:
/// the visible buffer, or only its blur region pieces.
pub(super) fn pieces(surface: &Surface, clip: Rect) -> impl Iterator<Item = Rect> + '_ {
    let shown = surface.buffer_rect().clip(surface.content());
    let limited = surface.blur_limited();
    let whole = (!limited).then_some(clip);

    surface
        .blur_pieces(clip)
        .filter(move |_| limited)
        .chain(whole)
        .map(move |rect| rect.clip(shown))
        .filter(|rect| visible(*rect))
}

fn expand(rect: Rect, by: i32) -> Rect {
    Rect::new(
        rect.x.saturating_sub(by),
        rect.y.saturating_sub(by),
        rect.w.saturating_add(2 * by),
        rect.h.saturating_add(2 * by),
    )
}

pub(super) fn scene(state: &State) -> Scene<'_> {
    Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        pixel_pool: None,
    }
}

/// Damage that reaches filtered surfaces through their backdrops.
#[derive(Default)]
pub(super) struct Propagation {
    history: History,
    /// Output areas that changed under whatever lies above their surface.
    changes: Vec<(u32, Rect)>,
}

impl Propagation {
    /// Records the committed damage of `surface`.
    pub fn commit(&mut self, surface: &Surface) {
        if surface.rect.is_none() {
            return;
        }

        let buffer = surface.buffer_rect();

        for r in surface.damage.iter() {
            let rect = Rect::new(
                buffer.x.saturating_add(r.x),
                buffer.y.saturating_add(r.y),
                r.w,
                r.h,
            );
            self.changes
                .push((surface.id, rect.clip(surface.content())));
        }
    }

    /// Software frames propagate through effects/cache instead.
    pub fn clear(&mut self) {
        self.changes.clear();
    }

    /// Adds each change, widened by the blur halo, to the filtered surfaces
    /// above it, and their own changes to the surfaces above them.
    pub fn apply(&mut self, state: &mut State) {
        let enabled = state.effects_enabled;
        let scene = Scene {
            surfaces: &state.surfaces,
            model: &state.model,
            bounds: state.bounds(),
            pixel_pool: None,
        };

        let changes = &mut self.changes;

        self.history.update(scene, &mut state.dirty, |id, area, _| {
            changes.push((id, area))
        });

        let mut next = 0;

        while let Some(&(source, area)) = changes.get(next) {
            next += 1;

            for above in scene.ordered().skip_while(|s| s.id != source).skip(1) {
                let Some(tile) = above.rect.filter(|_| filtered(enabled, above)) else {
                    continue;
                };

                let reach = expand(area, Grid::new(above.effects.blur).halo()).clip(tile);

                if visible(reach) {
                    state.dirty.add(reach);
                    changes.push((above.id, reach));
                }
            }
        }

        changes.clear();
    }
}

/// Records the backdrop of every filtered surface piece under this frame's damage.
pub(super) fn prepare(state: &State, uploads: &mut Uploads<'_>) -> Result<Backdrops> {
    let scene = scene(state);
    let mut frame = Frame {
        state,
        scene,
        uploads,
        backdrops: Backdrops::new(),
    };

    if !scene.ordered().any(|s| filtered(state.effects_enabled, s)) {
        frame.uploads.release_effects();
        return Ok(frame.backdrops);
    }

    for damage in state.dirty.iter() {
        frame.under(damage.clip(scene.bounds), None)?;
    }

    Ok(frame.backdrops)
}

struct Frame<'a, 'u, 'c> {
    state: &'a State,
    scene: Scene<'a>,
    uploads: &'u mut Uploads<'c>,
    backdrops: Backdrops,
}

impl<'a> Frame<'a, '_, '_> {
    /// Prepares the backdrops that painting `area` needs, for surfaces below
    /// `target` or for all surfaces.
    fn under(&mut self, area: Rect, target: Option<&Surface>) -> Result<()> {
        if !visible(area) {
            return Ok(());
        }

        let scene = self.scene;
        let lower = scene
            .ordered()
            .take_while(|s| target.is_none_or(|target| s.id != target.id));

        for surface in lower.filter(|s| filtered(self.state.effects_enabled, s)) {
            let clip = surface.rect.unwrap().clip(area);

            if !visible(clip) {
                continue;
            }

            for rect in pieces(surface, clip) {
                self.backdrop(surface, rect)?;
            }
        }

        Ok(())
    }

    /// Records the filtered backdrop of `surface` behind output `rect`.
    fn backdrop(&mut self, surface: &'a Surface, rect: Rect) -> Result<()> {
        if self.backdrops.contains_key(&key(surface, rect)) {
            return Ok(());
        }

        let grid = Grid::new(surface.effects.blur);
        let bounds = self.scene.bounds;

        // A blur region clamps samples to its bounds, like effects/cache.
        let clamp = surface
            .blur_bounds()
            .map_or(bounds, |region| region.clip(bounds));
        let source = expand(rect, grid.halo()).clip(clamp);

        if !visible(source) {
            return Err(Error::other("backdrop outside its sample bounds"));
        }

        self.under(source, Some(surface))?;

        let mut layer = self.uploads.layer(area(source))?;
        scene::paint_below(self.state, &mut layer, surface, source, &self.backdrops)?;
        let image = layer.finish();

        let spec = BlurSpec {
            scale: grid.scale,
            sigma: grid.sigma(),
            reach: grid.reach(),
            frost: surface.effects.frost,
        };

        let blurred = self.uploads.blur(image, area(rect), spec)?;
        self.backdrops.insert(key(surface, rect), blurred);

        Ok(())
    }
}
