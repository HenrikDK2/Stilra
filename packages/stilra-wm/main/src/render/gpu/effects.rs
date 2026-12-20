//! Backdrop blur and frost on the Vulkan renderer.
//!
//! Like effects/cache, a filtered surface rebuilds its backdrop from the
//! surfaces below it, never from the output it draws into. Each filtered
//! surface keeps its blurred grid cells in a GPU cache; only cells whose
//! backdrop changed (propagation.rs marks them stale) are filtered again.
//! All filtering of a frame is recorded before its paint pass begins; lower
//! filtered surfaces that show through a backdrop are brought up to date first.
use super::scene::{self, area, visible};
use crate::effects::{Backdrop, Grid, Scene};
use crate::state::{State, Surface};
use std::collections::{HashMap, HashSet};
use std::io::{Error, Result};
use stilra_sys_vulkan::vk::{BlurSpec, Blurred, Uploads};
use wm_core::layout::Rect;

/// Stale rects kept per cache before they merge into their bounding box.
const STALE_LIMIT: usize = 16;
/// Bound the empty map retained between frames, even after a deep window stack.
const BACKDROP_LIMIT: usize = 64;

/// Blurred backdrops of one frame, by surface id.
pub(super) type Backdrops = HashMap<u32, Blurred>;

/// Whether `surface` shows a filtered backdrop: an opaque surface at full
/// opacity hides it.
pub(super) fn filtered(effects_enabled: bool, surface: &Surface) -> bool {
    effects_enabled
        && surface.rect.is_some()
        && (surface.effects.blur != 0 || surface.effects.frost != 0)
        && (surface.alpha || !surface.full_opacity())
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

/// What a cache's cells depend on besides the backdrop pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    /// Output area whose backdrop the cache holds.
    area: Rect,
    /// Bounds that samples clamp into.
    clamp: Rect,
    radius: u16,
    backdrop: Backdrop,
    background: [u8; 4],
    inactive_outline: stilra_color::Rgba,
}

struct Entry {
    key: Key,
    /// Output rects whose cells must be filtered again.
    stale: Vec<Rect>,
}

/// Wm-side state of the per-surface GPU blur caches.
#[derive(Default)]
pub(super) struct BlurCaches {
    entries: HashMap<u32, Entry>,
    live: HashSet<u32>,
    scratch: Option<Backdrops>,
}

impl BlurCaches {
    /// The frame owns this map until submission. Errors drop it in place.
    fn take_backdrops(&mut self) -> Backdrops {
        self.scratch.take().unwrap_or_default()
    }

    /// PERF: vk-backdrop-reuse — keep buckets only. Blurred handles are
    /// frame-local. See pruned_backdrop_updates_keep_pixels_and_sampling_borders.
    pub(super) fn recycle(&mut self, mut backdrops: Backdrops) {
        // opt-switch: owner=gpu since=2026-12-20
        if stilra_sys::opt!("vk-backdrop-reuse")
            && !self.live.is_empty()
            && (1..=BACKDROP_LIMIT).contains(&backdrops.capacity())
        {
            stilra_sys::opt_active!("vk-backdrop-reuse");
            backdrops.clear();
            self.scratch = Some(backdrops);
        }
    }

    /// Marks the cells under output `rect` of surface `id` stale.
    pub fn stale(&mut self, id: u32, rect: Rect) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        let rect = rect.clip(entry.key.area);

        if !visible(rect) || entry.stale.iter().any(|old| old.clip(rect) == rect) {
            return;
        }

        // A later broad update makes earlier contained updates redundant.
        entry.stale.retain(|old| old.clip(rect) != *old);
        entry.stale.push(rect);

        if entry.stale.len() > STALE_LIMIT {
            let bounds = entry.stale.iter().copied().reduce(bounding).unwrap();
            entry.stale.clear();
            entry.stale.push(bounds);
        }
    }

    /// Forgets every cache, so each one is filtered again in full. Changes
    /// on frames Vulkan does not compose do not reach the caches.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.scratch = None;
    }
}

fn bounding(first: Rect, second: Rect) -> Rect {
    let left = first.x.min(second.x);
    let top = first.y.min(second.y);
    let right = (first.x + first.w).max(second.x + second.w);
    let bottom = (first.y + first.h).max(second.y + second.h);

    Rect::new(left, top, right - left, bottom - top)
}

/// Brings the caches of filtered surfaces under this frame's damage up to
/// date. Returns their backdrops and how many stale rects were filtered.
pub(super) fn prepare(
    state: &State,
    uploads: &mut Uploads<'_>,
    caches: &mut BlurCaches,
) -> Result<(Backdrops, usize)> {
    let scene = scene(state);
    let enabled = state.render.effects_enabled;
    // Walking the stack visits every layer and every floating root. A flat
    // scan can rule out all backdrops before we need the stack membership.
    caches.live.clear();
    if enabled && scene.surfaces.iter().any(|s| filtered(enabled, s)) {
        caches.live.extend(
            scene
                .ordered()
                .filter(|s| filtered(enabled, s))
                .map(|s| s.id),
        );
    }

    let live = &caches.live;
    caches.entries.retain(|id, _| live.contains(id));
    uploads.retain_blur_caches(|id| live.contains(&id));
    let any_live = !live.is_empty();

    let mut frame = Frame {
        state,
        scene,
        uploads,
        backdrops: caches.take_backdrops(),
        caches,
        refiltered: 0,
    };

    if !any_live {
        if !state.render.anim.overview.visible() {
            frame.uploads.release_effects();
        }

        return Ok((frame.backdrops, 0));
    }

    for damage in state.dirty.iter() {
        frame.under(damage.clip(scene.bounds), None)?;
    }

    Ok((frame.backdrops, frame.refiltered))
}

struct Frame<'a, 'u, 'c> {
    state: &'a State,
    scene: Scene<'a>,
    uploads: &'u mut Uploads<'c>,
    caches: &'u mut BlurCaches,
    backdrops: Backdrops,
    refiltered: usize,
}

impl Frame<'_, '_, '_> {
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

        for surface in lower.filter(|s| filtered(self.state.render.effects_enabled, s)) {
            if self.backdrops.contains_key(&surface.id) {
                continue;
            }

            let clip = surface.rect.unwrap().clip(area);

            if visible(clip) && pieces(surface, clip).next().is_some() {
                self.backdrop(surface)?;
            }
        }

        Ok(())
    }

    /// Filters the stale cells of `surface`'s cache and records its backdrop.
    fn backdrop(&mut self, surface: &Surface) -> Result<()> {
        let grid = Grid::new(surface.effects.blur);
        let bounds = self.scene.bounds;

        // A blur region clamps samples to its bounds, like effects/cache.
        let region = surface.blur_bounds();
        let clamp = region.map_or(bounds, |region| region.clip(bounds));
        let shown = surface.buffer_rect().clip(surface.content());
        let key = Key {
            background: self.state.desktop_pixel(),
            inactive_outline: self.state.theme.outline_inactive,
            area: shown.clip(clamp),
            clamp,
            radius: surface.effects.blur,
            backdrop: surface.backdrop,
        };

        let spec = BlurSpec {
            scale: grid.scale,
            sigma: grid.sigma(),
            reach: grid.reach(),
            frost: surface.effects.frost,
            smooth: surface.backdrop.smooth(),
        };

        if !visible(key.area) {
            return Err(Error::other("filtered surface without an area"));
        }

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
            if surface.backdrop.full_window()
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

            self.under(source, Some(surface))?;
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
mod tests;

#[cfg(feature = "unit-tests")]
pub(super) mod propagation_test_support;
