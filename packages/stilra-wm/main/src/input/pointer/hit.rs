//! Global pointer/touch/tablet hit-testing against arranged surfaces.

use crate::{
    handlers::{ModalBlocks, shell::xdg_dialog::DialogState as _},
    state::{State, Surface},
};
use wm_core::layout::Rect;

/// Layer and place in the window stack: orders surfaces from the bottom to the top.
type StackKey = (i8, Option<usize>);

use wm_seat_model::coalesce::HitCacheEntry;

#[inline]
fn rect_contains(rect: Rect, x: i32, y: i32) -> bool {
    x >= rect.x
        && y >= rect.y
        && x < rect.x.saturating_add(rect.w)
        && y < rect.y.saturating_add(rect.h)
}

/// Shrinks `valid` so it does not intersect `occluder` while still containing
/// `(px, py)`. Returns `None` if `occluder` covers `(px, py)`.
fn clip_out_occluder(valid: Rect, occluder: Rect, (px, py): (i32, i32)) -> Option<Rect> {
    let overlap = valid.clip(occluder);
    if overlap.w <= 0 || overlap.h <= 0 {
        return Some(valid);
    }
    if rect_contains(overlap, px, py) {
        return None;
    }

    let vx2 = valid.x.saturating_add(valid.w);
    let vy2 = valid.y.saturating_add(valid.h);
    let ox2 = overlap.x.saturating_add(overlap.w);
    let oy2 = overlap.y.saturating_add(overlap.h);

    let mut best: Option<Rect> = None;
    let mut best_area: i64 = 0;

    let candidates = [
        // Left of occluder
        (px < overlap.x).then(|| Rect::new(valid.x, valid.y, overlap.x - valid.x, valid.h)),
        // Right of occluder
        (px >= ox2).then(|| Rect::new(ox2, valid.y, vx2 - ox2, valid.h)),
        // Above occluder
        (py < overlap.y).then(|| Rect::new(valid.x, valid.y, valid.w, overlap.y - valid.y)),
        // Below occluder
        (py >= oy2).then(|| Rect::new(valid.x, oy2, valid.w, vy2 - oy2)),
    ];

    for cand in candidates.into_iter().flatten() {
        if cand.w > 0 && cand.h > 0 && rect_contains(cand, px, py) {
            let area = i64::from(cand.w) * i64::from(cand.h);
            if area > best_area {
                best = Some(cand);
                best_area = area;
            }
        }
    }

    best
}

pub(crate) trait PointerHitState {
    /// Invalidates the O(1) pointer hit-test cache. Must be called whenever
    /// surface layout, stacking, mapping, popups, layers, modals, input
    /// regions, or subsurfaces change.
    fn invalidate_hit_cache(&self);

    /// Topmost input surface at a global point (pointer, touch, tablet).
    fn input_target(&self, point: (f64, f64)) -> Option<&Surface>;
}

impl PointerHitState for State {
    #[inline]
    fn invalidate_hit_cache(&self) {
        self.pointer.motion.hit_cache.invalidate();
    }

    fn input_target(&self, point: (f64, f64)) -> Option<&Surface> {
        self.surface_at(point, None)
    }
}

pub(super) trait PointerHitStateParent {
    /// Topmost input surface at `(x, y)`, skipping the window tree rooted at
    /// `excluded_root` (the window being dragged by a toplevel drag).
    fn surface_at(&self, pos: (f64, f64), excluded_root: Option<u32>) -> Option<&Surface>;
}

impl PointerHitStateParent for State {
    fn surface_at(&self, (x, y): (f64, f64), excluded_root: Option<u32>) -> Option<&Surface> {
        let px = x.floor() as i32;
        let py = y.floor() as i32;
        let locked = self.session.lock.locked();

        // PERF: O(1) pointer hit-test fast path while staying inside the cached
        // unoccluded rectangle of the last hit surface.
        if excluded_root.is_none()
            && let Some(cached) = self.pointer.motion.hit_cache.entry.get()
            && cached.generation == self.pointer.motion.hit_cache.generation.get()
            && cached.locked == locked
            && cached.surface_count == self.surfaces.len()
            && rect_contains(cached.valid_rect, px, py)
            && let Some(s) = self.surfaces.get(cached.index)
            && s.id == cached.surface_id
            && s.rect == Some(cached.surface_rect)
            && s.mapped
            && !s.drag.role
            && s.regions.input.is_none()
        {
            return Some(s);
        }

        self.surface_at_uncached((x, y), excluded_root, true)
    }
}

trait PointerHitStateLocal {
    /// Whether `surface` is a lock surface (or a subsurface attached to one).
    fn is_lock_input_surface(&self, surface: &Surface) -> bool;

    fn surface_at_uncached(
        &self,
        pos: (f64, f64),
        excluded_root: Option<u32>,
        populate_cache: bool,
    ) -> Option<&Surface>;

    fn stack_key(&self, surface: &Surface) -> StackKey;

    /// A part of `rect` around `point` that no surface above `target`, which shows there,
    /// covers; `None` when one covers the point.
    fn unoccluded_around(
        &self,
        point: (i32, i32),
        target: (u32, StackKey),
        rect: Rect,
    ) -> Option<Rect>;
}

impl PointerHitStateLocal for State {
    fn is_lock_input_surface(&self, surface: &Surface) -> bool {
        if surface.lock.is_some() {
            return true;
        }
        let mut parent = surface.sub.as_ref().map(|sub| &sub.parent);
        for _ in 0..=8 {
            let Some(obj) = parent else {
                return false;
            };
            let Some(next) = self.surfaces.iter().find(|s| &s.obj == obj) else {
                return false;
            };
            if next.lock.is_some() {
                return true;
            }
            parent = next.sub.as_ref().map(|sub| &sub.parent);
        }
        false
    }

    fn surface_at_uncached(
        &self,
        (x, y): (f64, f64),
        excluded_root: Option<u32>,
        populate_cache: bool,
    ) -> Option<&Surface> {
        let locked = self.session.lock.locked();
        let px = x.floor() as i32;
        let py = y.floor() as i32;
        let point = Rect::new(px, py, 1, 1);

        let mut modal: Option<Option<ModalBlocks>> = None;
        let mut best: Option<(usize, &Surface)> = None;
        let mut best_key: Option<StackKey> = None;

        for (index, s) in self.surfaces.iter().enumerate() {
            if !s.rect.is_some_and(|r| r.clip(point) == point)
                || (locked && !self.is_lock_input_surface(s))
                || s.drag.role
                || !excluded_root.is_none_or(|id| s.id != id && s.order.root != Some(id))
                || !s.accepts_input_at((x, y))
            {
                continue;
            }

            if modal
                .get_or_insert_with(|| self.modal_blocks())
                .as_ref()
                .is_some_and(|blocks| blocks.blocks(&self.surfaces, index))
            {
                continue;
            }

            if let Some((_, prev)) = best {
                let prev_key = *best_key.get_or_insert_with(|| self.stack_key(prev));
                let cur_key = self.stack_key(s);

                if cur_key >= prev_key {
                    best = Some((index, s));
                    best_key = Some(cur_key);
                }
            } else {
                best = Some((index, s));
            }
        }

        let (best_index, best_surface) = best?;

        // PERF: populate O(1) hit-test cache with the unoccluded sub-rect around
        // `(px, py)` so subsequent pointer motion inside this surface skips O(N) scans.
        if populate_cache
            && excluded_root.is_none()
            && !matches!(modal, Some(Some(_)))
            && best_surface.mapped
            && best_surface.regions.input.is_none()
            && let Some(surface_rect) = best_surface.rect
        {
            let key = best_key.unwrap_or_else(|| self.stack_key(best_surface));
            let valid = self.unoccluded_around((px, py), (best_surface.id, key), surface_rect);

            if let Some(valid_rect) = valid {
                self.pointer.motion.hit_cache.entry.set(Some(HitCacheEntry {
                    index: best_index,
                    surface_id: best_surface.id,
                    surface_rect,
                    valid_rect,
                    surface_count: self.surfaces.len(),
                    locked,
                    generation: self.pointer.motion.hit_cache.generation.get(),
                }));
            }
        }

        Some(best_surface)
    }

    fn stack_key(&self, surface: &Surface) -> StackKey {
        let window = self
            .model
            .stack()
            .position(|id| Some(id) == surface.order.root);

        (surface.order.layer, window)
    }

    fn unoccluded_around(
        &self,
        point: (i32, i32),
        (target, target_key): (u32, StackKey),
        rect: Rect,
    ) -> Option<Rect> {
        let locked = self.session.lock.locked();
        let mut valid = rect;

        for other in &self.surfaces {
            if other.id == target
                || other.drag.role
                || (locked && !self.is_lock_input_surface(other))
            {
                continue;
            }

            let Some(occluder) = other.rect else {
                continue;
            };

            if !valid.clip(occluder).is_empty() && self.stack_key(other) >= target_key {
                valid = clip_out_occluder(valid, occluder, point)?;
            }
        }

        Some(valid)
    }
}

/// Private helpers of [`Surface`] for this module.
trait PointerHitLocalSurface: Sized {
    fn accepts_input_at(&self, point: (f64, f64)) -> bool;
}

impl PointerHitLocalSurface for Surface {
    fn accepts_input_at(&self, point: (f64, f64)) -> bool {
        let Some(region) = &self.regions.input else {
            return true;
        };

        if region.is_empty() {
            return false;
        }

        let rect = self.buffer_rect();
        let (x, y) = self.scale.local_point(point, (rect.x, rect.y));

        region.covers(Rect::new(x.floor() as i32, y.floor() as i32, 1, 1))
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn cached_surface_at_matches_uncached_and_respects_occluders_and_invalidation() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.surfaces[0].mapped = true;
        state.surfaces[0].rect = Some(Rect::new(0, 0, 500, 500));
        state.surfaces[0].order.layer = 0;
        state.surfaces[1].mapped = true;
        state.surfaces[1].rect = Some(Rect::new(200, 200, 100, 100));
        state.surfaces[1].order.layer = 1;
        state.invalidate_hit_cache();

        // Probe points across both unoccluded and occluded regions; cached must always match uncached.
        let points = [
            (50.0, 50.0),
            (100.0, 100.0),
            (199.0, 250.0),
            (250.0, 250.0),
            (299.0, 299.0),
            (300.0, 250.0),
            (450.0, 450.0),
            (600.0, 600.0),
        ];

        for point in points {
            let cached = state.surface_at(point, None).map(|s| s.id);
            let uncached = state.surface_at_uncached(point, None, false).map(|s| s.id);
            assert_eq!(cached, uncached, "mismatch at {point:?}");
        }

        // Verify cache populates on unoccluded surface and invalidates when geometry/stack changes.
        let id0 = state.surfaces[0].id;
        let id1 = state.surfaces[1].id;
        assert_eq!(
            state.surface_at((50.0, 50.0), None).map(|s| s.id),
            Some(id0)
        );
        assert!(state.pointer.motion.hit_cache.entry.get().is_some());

        // Move higher-stacking surface over (50, 50) and invalidate.
        state.surfaces[1].rect = Some(Rect::new(0, 0, 100, 100));
        state.invalidate_hit_cache();
        assert_eq!(
            state.surface_at((50.0, 50.0), None).map(|s| s.id),
            Some(id1)
        );
        assert_eq!(
            state
                .surface_at_uncached((50.0, 50.0), None, false)
                .map(|s| s.id),
            Some(id1)
        );
    }
}
