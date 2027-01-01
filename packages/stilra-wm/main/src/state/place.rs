//! Where surfaces that hang from a parent sit: subsurfaces and popups.
use crate::input::pointer::hit::PointerHitState as _;
use crate::state::access::AccessState as _;
use crate::state::{MAX_NESTING_DEPTH, State, Surface};
use std::cell::RefCell;
use std::collections::HashMap;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wm_core::layout::Rect;

thread_local! {
    static SURFACE_INDEX: RefCell<HashMap<ObjectId, usize>> = RefCell::new(HashMap::new());
}

pub(crate) trait PlaceState {
    fn position_children(&mut self);

    /// The content area of popup `id`'s parent and where the popup sits on it, both on screen.
    fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)>;

    /// `popup_rect` of `popup` under `parent`; `None` while the parent is off screen.
    fn popup_rect_on(&self, popup: &Surface, parent: &Surface) -> Option<(Rect, Rect)>;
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

    fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)> {
        let popup = self.surfaces.iter().find(|s| s.id == id)?;
        let parent = &popup.popups.xdg.as_ref()?.parent;
        let parent = self.surfaces.iter().find(|s| s.obj == *parent)?;

        self.popup_rect_on(popup, parent)
    }

    fn popup_rect_on(&self, popup: &Surface, parent: &Surface) -> Option<(Rect, Rect)> {
        parent.rect?;
        let content = parent.content();
        let placed = popup
            .popups
            .xdg
            .as_ref()?
            .placed(content, parent.scale, self.bounds())?;

        Some((content, placed))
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
