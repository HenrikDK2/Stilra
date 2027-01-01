use crate::handlers::{State, wl_subsurface, wl_surface::WlSurface};
use crate::state::MAX_NESTING_DEPTH;
use std::cell::RefCell;
use std::collections::HashMap;
use wayland_server::{Resource, backend::ObjectId};
use wm_core::layout::Rect;

thread_local! {
    static ORDER: RefCell<Vec<(isize, usize)>> = const { RefCell::new(Vec::new()) };
    static SURFACE_INDEX: RefCell<HashMap<ObjectId, usize>> = RefCell::new(HashMap::new());
}

pub(super) fn stage_place(
    state: &mut State,
    obj: &wl_subsurface::WlSubsurface,
    surface: &WlSurface,
    parent: &WlSurface,
    sibling: WlSurface,
    above: bool,
) {
    ORDER.with_borrow_mut(|order| {
        order.clear();
        let mut pending = false;
        for (index, item) in state.surfaces.iter().enumerate() {
            if item.obj == *parent {
                order.push((0, index));
            } else if let Some(sub) = &item.sub
                && sub.parent == *parent
            {
                pending |= sub.place.is_some();
                // Newly attached siblings start on top, in attachment order.
                order.push((sub.place.unwrap_or(isize::MAX), index));
            }
        }
        if pending {
            order.sort_unstable();
        }
        let Some(index) = order
            .iter()
            .position(|&(_, i)| state.surfaces[i].obj == *surface)
        else {
            return;
        };
        let child = order.remove(index);
        let Some(anchor) = order
            .iter()
            .position(|&(_, i)| state.surfaces[i].obj == sibling)
        else {
            obj.post_error(
                wl_subsurface::Error::BadSurface,
                "surface is not a sibling or parent",
            );
            return;
        };
        order.insert(anchor + usize::from(above), child);
        let Some(origin) = order
            .iter()
            .position(|&(_, i)| state.surfaces[i].obj == *parent)
        else {
            return;
        };
        for (rank, &(_, index)) in order.iter().enumerate() {
            if rank != origin
                && let Some(sub) = &mut state.surfaces[index].sub
            {
                sub.place = Some(rank as isize - origin as isize);
                sub.place_dirty = true;
            }
        }
    });
}

pub(crate) trait PlaceState {
    fn position_children(&mut self);
}

impl PlaceState for State {
    fn position_children(&mut self) {
        if self.surfaces.iter().all(|surface| surface.sub.is_none()) {
            return;
        }

        self.invalidate_hit_cache();

        // Surfaces are not reordered below, so one cleared scratch index serves every pass.
        SURFACE_INDEX.with(|cell| {
            let mut index = cell.borrow_mut();
            index.clear();
            index.extend(
                self.surfaces
                    .iter()
                    .enumerate()
                    .map(|(slot, surface)| (surface.obj.id(), slot)),
            );

            // Each pass settles one more level of the tree.
            for _ in 0..=MAX_NESTING_DEPTH {
                let mut changed = false;

                for slot in 0..self.surfaces.len() {
                    let Some(surface) = self.surfaces.get(slot) else {
                        continue;
                    };

                    let Some(sub) = &surface.sub else { continue };
                    let parent = index
                        .get(&sub.parent.id())
                        .and_then(|&parent| self.surfaces.get(parent));
                    let stack = parent.map_or(0, |parent| parent.order.layer);
                    let rect = parent
                        .and_then(|parent| {
                            parent.rect.map(|_| (parent.buffer_rect(), parent.scale))
                        })
                        .filter(|_| surface.mapped)
                        .map(|(parent_rect, scale)| {
                            sub.placed(parent_rect, scale, (surface.image.w, surface.image.h))
                        });

                    if surface.rect != rect || surface.order.layer != stack {
                        self.update_surface_rect(slot, rect, stack, surface.rect);
                        changed = true;
                    }
                }

                if !changed {
                    break;
                }
            }
        });
    }
}

trait PlaceStateLocal {
    fn update_surface_rect(
        &mut self,
        slot: usize,
        rect: Option<Rect>,
        stack: i8,
        old_rect: Option<Rect>,
    );
}

impl PlaceStateLocal for State {
    fn update_surface_rect(
        &mut self,
        slot: usize,
        rect: Option<Rect>,
        stack: i8,
        old_rect: Option<Rect>,
    ) {
        if let Some(old) = old_rect {
            self.dirty.add(old);
        }
        if let Some(new_rect) = rect {
            self.dirty.add(new_rect);
        }
        let surf = &mut self.surfaces[slot];
        surf.rect = rect;
        surf.order.layer = stack;
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use wm_core::layout::Rect;

    #[stilra_unit::test]
    fn position_children_reuses_index_without_stale_entries() {
        let (_display, mut state, _connection) = crate::testing::pass::subsurface::pair();
        let child_obj = state.surfaces[1].obj.clone();

        state.surfaces[0].rect = Some(Rect::new(10, 20, 100, 100));
        state.surfaces[0].order.layer = 1;
        state.surfaces[1].mapped = true;
        state.surfaces[1].image.w = 30;
        state.surfaces[1].image.h = 40;

        state.position_children();
        assert_eq!(state.surfaces[1].rect, Some(Rect::new(10, 20, 30, 40)));
        assert_eq!(state.surfaces[1].order.layer, 1);

        let capacity = SURFACE_INDEX.with(|cell| cell.borrow().capacity());
        state.dirty.clear();
        state.position_children();
        assert!(state.dirty.is_empty(), "unchanged call must not dirty");
        assert_eq!(
            SURFACE_INDEX.with(|cell| cell.borrow().capacity()),
            capacity,
            "index must retain capacity across commits"
        );

        // Removing the parent must not match a stale index entry.
        state.surfaces.retain(|surface| surface.obj == child_obj);
        state.position_children();
        assert_eq!(state.surfaces[0].rect, None);
        assert_eq!(state.surfaces[0].order.layer, 0);
    }
}
