//! Where surfaces that hang from a parent sit: subsurfaces and popups.
use crate::hit::PointerHitState as _;
use std::cell::RefCell;
use std::collections::HashMap;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wm_core_api::layout::Rect;
use wm_state::{MAX_NESTING_DEPTH, State, Surface};

thread_local! {
    static SURFACE_INDEX: RefCell<HashMap<ObjectId, usize>> = RefCell::new(HashMap::new());
}

pub trait PlaceState {
    fn position_children(&mut self);

    /// The content area of popup `id`'s parent and where the popup sits on it, both on screen.
    fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)>;

    /// `popup_rect` of `popup` under `parent`; `None` while the parent is off screen.
    fn popup_rect_on(&self, popup: &Surface, parent: &Surface) -> Option<(Rect, Rect)>;
}

impl PlaceState for State {
    #[inline]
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

    #[inline]
    fn popup_rect(&self, id: u32) -> Option<(Rect, Rect)> {
        let popup = self.surfaces.iter().find(|s| s.id == id)?;
        let parent = &popup.popups.xdg.as_ref()?.parent;
        let parent = self.surfaces.iter().find(|s| s.obj == *parent)?;

        self.popup_rect_on(popup, parent)
    }

    #[inline]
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

/// The scratch index's capacity, for the test that it is reused.
#[cfg(feature = "unit-tests")]
pub fn surface_index_capacity() -> usize {
    SURFACE_INDEX.with(|cell| cell.borrow().capacity())
}
