//! Backdrop blur and frost on the Vulkan renderer.
//!
//! Like effects/cache, a filtered surface rebuilds its backdrop from the
//! surfaces below it, never from the output it draws into. Each filtered
//! surface keeps its blurred grid cells in a GPU cache; only cells whose
//! backdrop changed (propagation.rs marks them stale) are filtered again.
//! All filtering of a frame is recorded before its paint pass begins; lower
//! filtered surfaces that show through a backdrop are brought up to date first.
use crate::commit::hints::HintsSurfaceOps as _;
use crate::render::effects::EffectsSurface as _;
use crate::render::effects::animated::EffectsAnimatedSurface as _;
use crate::render::fill::FillState as _;
use crate::state::access::AccessState as _;
mod caches;
#[cfg(feature = "unit-tests")]
use caches::BACKDROP_LIMIT;
pub(super) use caches::BlurCaches;
use caches::Entry;
use caches::Key;

use super::scene::area;
use super::scene::visible;
use super::scene::{self};
use crate::effects::Grid;
use crate::effects::Scene;
use crate::state::State;
use crate::state::Surface;
use std::collections::HashMap;
use std::io::Error;
use std::io::Result;
use stilra_sys_vulkan::vk::BlurSpec;
use stilra_sys_vulkan::vk::Blurred;
use stilra_sys_vulkan::vk::HdrSceneParams;
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;

/// Blurred backdrops of one frame, by surface id.
pub(super) type Backdrops = HashMap<u32, Blurred>;

/// Whether `surface` shows a filtered backdrop: an opaque surface at full
/// opacity hides it.
pub(super) fn filtered(effects_enabled: bool, surface: &Surface) -> bool {
    effects_enabled
        && (surface.rect.is_some() || surface.visual.is_some())
        && (surface.material.effects.blur != 0 || surface.material.effects.frost != 0)
        && (surface.image.alpha || !surface.full_opacity())
}

/// Output rects of `clip` behind which `surface` shows its filtered backdrop where this
/// frame draws it: the visible buffer, or only its blur region pieces.
pub(super) fn pieces(surface: &Surface, clip: Rect) -> impl Iterator<Item = Rect> + '_ {
    let shown = surface.backdrop_shown().unwrap_or_default();
    let limited = surface.blur_limited();
    let whole = (!limited).then_some(clip);

    surface
        .drawn_blur_pieces(clip)
        .filter(move |_| limited)
        .chain(whole)
        .map(move |rect| rect.clip(shown))
        .filter(|rect| visible(*rect))
}

pub(super) fn expand(rect: Rect, by: i32) -> Rect {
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
        background: state.desktop_pixel(),
    }
}

/// Brings the caches of filtered surfaces under this frame's damage up to
/// date, reusing already-computed unified HDR scene parameters.
pub(super) fn prepare_for_frame(
    state: &State,
    hdr_params: Option<HdrSceneParams>,
    uploads: &mut Uploads<'_>,
    caches: &mut BlurCaches,
) -> Result<(Backdrops, usize)> {
    prepare_inner(
        state,
        Some(super::hdr_scene::params_key_of(hdr_params)),
        uploads,
        caches,
    )
}

/// Brings the caches of filtered surfaces under this frame's damage up to
/// date. Returns their backdrops and how many stale rects were filtered.
#[cfg(feature = "unit-tests")]
pub(super) fn prepare(
    state: &State,
    uploads: &mut Uploads<'_>,
    caches: &mut BlurCaches,
) -> Result<(Backdrops, usize)> {
    prepare_inner(state, None, uploads, caches)
}

fn prepare_inner(
    state: &State,
    hdr_params: Option<Option<[u32; 14]>>,
    uploads: &mut Uploads<'_>,
    caches: &mut BlurCaches,
) -> Result<(Backdrops, usize)> {
    let scene = scene(state);
    let any_live = caches.sync_live(state, scene, |live| {
        uploads.retain_blur_caches(|id| live.binary_search(&id).is_ok());
    });
    let backdrops = caches.take_backdrops();

    if !any_live {
        if !state.render.anim.overview.visible() {
            uploads.release_effects();
        }

        return Ok((backdrops, 0));
    }

    let ordered = std::mem::take(&mut caches.ordered);
    let mut frame = Frame {
        state,
        scene,
        hdr_params,
        ordered,
        uploads,
        caches,
        backdrops,
        refiltered: 0,
    };

    let result = frame.run();
    let Frame {
        ordered,
        caches,
        backdrops,
        refiltered,
        ..
    } = frame;
    caches.ordered = ordered;
    result?;

    Ok((backdrops, refiltered))
}

struct Frame<'a, 'u, 'c> {
    state: &'a State,
    scene: Scene<'a>,
    hdr_params: Option<Option<[u32; 14]>>,
    ordered: Vec<usize>,
    uploads: &'u mut Uploads<'c>,
    caches: &'u mut BlurCaches,
    backdrops: Backdrops,
    refiltered: usize,
}

impl Frame<'_, '_, '_> {
    fn run(&mut self) -> Result<()> {
        for damage in self.state.dirty.iter() {
            if self.backdrops.len() == self.ordered.len() {
                break;
            }

            self.under(damage.clip(self.scene.bounds), self.ordered.len())?;
        }

        Ok(())
    }

    fn hdr_params(&mut self) -> Option<[u32; 14]> {
        *self
            .hdr_params
            .get_or_insert_with(|| super::hdr_scene::params_key(self.state))
    }

    /// Prepares the backdrops that painting `area` needs, for filtered surfaces
    /// below `limit` in `self.ordered`.
    fn under(&mut self, area: Rect, limit: usize) -> Result<()> {
        if !visible(area) || limit == 0 {
            return Ok(());
        }

        for pos in 0..limit {
            let surface = &self.state.surfaces[self.ordered[pos]];
            if !self.backdrops.is_empty() && self.backdrops.contains_key(&surface.id) {
                continue;
            }

            let clip = surface.backdrop_shown().unwrap_or_default().clip(area);

            if visible(clip) && pieces(surface, clip).next().is_some() {
                self.backdrop(pos, surface)?;
            }
        }

        Ok(())
    }

    /// Filters the stale cells of `surface`'s cache and records its backdrop.
    fn backdrop(&mut self, pos: usize, surface: &Surface) -> Result<()> {
        let grid = Grid::new(surface.material.effects.blur);
        let hdr_params = self.hdr_params();
        let mut key = Key::for_surface_with(
            self.state,
            surface,
            self.scene.bounds,
            self.scene.background,
            hdr_params,
        );
        let existing = self.caches.entries.get(&surface.id);

        // Filtering a whole window costs more than keeping a larger cache for the rest of
        // an animation.
        if surface.visual.is_some()
            && let Some(entry) = existing
            && entry.key.area.clip(key.area) == key.area
            && entry.key.clamp.clip(key.clamp) == key.clamp
            && (Key {
                area: entry.key.area,
                clamp: entry.key.clamp,
                ..key
            }) == entry.key
        {
            key = entry.key;
        }

        if !visible(key.area) {
            return Err(Error::other("filtered surface without an area"));
        }

        let spec = BlurSpec {
            scale: grid.scale,
            sigma: grid.sigma(),
            reach: grid.reach(),
            frost: surface.material.effects.frost,
            smooth: surface.material.backdrop.smooth(),
        };

        // Warm fast path: unchanged cache key, no stale cells, and complete GPU cache.
        if let Some(entry) = existing
            && entry.key == key
            && entry.stale.is_empty()
            && let Some(blurred) = self.uploads.cached(surface.id, spec)
        {
            self.backdrops.insert(surface.id, blurred);
            return Ok(());
        }

        let clamp = key.clamp;
        let fresh = self.uploads.blur_cache(surface.id, area(key.area), spec)?;
        let entry = self
            .caches
            .entries
            .entry(surface.id)
            .or_insert_with(|| Entry {
                key,
                stale: vec![key.area],
            });

        if fresh || entry.key != key {
            entry.key = key;
            entry.stale.clear();
            entry.stale.push(key.area);
        }

        let mut stale = std::mem::take(&mut entry.stale);

        for rect in stale.iter().copied() {
            let rect = rect.clip(key.area);

            if !visible(rect) {
                continue;
            }

            let source = expand(rect, grid.halo()).clip(clamp);
            if surface.material.backdrop.full_window()
                && spec.scale == 4
                && let Some((id, image)) = scene::opaque_wallpaper(self.state, surface.id, source)
                && self.uploads.blur_opaque_into(
                    surface.id,
                    (id, area(image)),
                    area(source),
                    area(rect),
                    spec,
                )?
            {
                self.refiltered += 1;
                continue;
            }

            self.under(source, pos)?;
            let mut layer = self.uploads.layer(area(source))?;
            scene::paint_below(self.state, &mut layer, surface, source, &self.backdrops)?;
            let image = layer.finish();
            self.uploads
                .blur_into(surface.id, image, area(rect), spec)?;
            self.refiltered += 1;
        }

        stale.clear();
        self.caches.entries.get_mut(&surface.id).unwrap().stale = stale;

        let blurred = self
            .uploads
            .cached(surface.id, spec)
            .ok_or_else(|| Error::other("blur cache not written"))?;
        self.backdrops.insert(surface.id, blurred);

        Ok(())
    }
}

#[cfg(feature = "unit-tests")]
mod fast_path_tests;

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
pub(super) mod propagation_test_support;
