use super::{MAX_SUBSURFACE_DEPTH, NEXT_PLACE_SEQ};
use crate::handlers::{State, wl_subsurface, wl_surface::WlSurface};
use crate::state::Surface;
use std::collections::HashMap;
use wayland_server::Resource;

pub(in super::super) fn is_valid_sibling(
    surfaces: &[Surface],
    parent: &WlSurface,
    sibling: &WlSurface,
) -> bool {
    sibling == parent
        || surfaces
            .iter()
            .find(|w| w.obj == *sibling)
            .and_then(|w| w.sub.as_ref())
            .is_some_and(|other| other.parent == *parent)
}

pub(super) fn stage_place(
    state: &mut State,
    obj: &wl_subsurface::WlSubsurface,
    surface: &WlSurface,
    parent: &WlSurface,
    sibling: WlSurface,
    above: bool,
) {
    if !is_valid_sibling(&state.surfaces, parent, &sibling) {
        obj.post_error(
            wl_subsurface::Error::BadSurface,
            "surface is not a sibling or parent",
        );
        return;
    }
    let seq = NEXT_PLACE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(sub) = state.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
        sub.place = Some((sibling, above, seq));
    }
}

impl State {
    pub fn position_children(&mut self) {
        if self.surfaces.iter().all(|s| s.sub.is_none()) {
            return;
        }

        // Surfaces are not reordered below, so one index serves every pass.
        let index: HashMap<_, _> = self
            .surfaces
            .iter()
            .enumerate()
            .map(|(i, s)| (s.obj.id(), i))
            .collect();

        // Each pass settles one more level of the tree.
        for _ in 0..=MAX_SUBSURFACE_DEPTH {
            let mut changed = false;

            for i in 0..self.surfaces.len() {
                let Some(s) = self.surfaces.get(i) else {
                    continue;
                };

                let Some(sub) = &s.sub else { continue };
                let parent = index
                    .get(&sub.parent.id())
                    .and_then(|&parent| self.surfaces.get(parent));
                let stack = parent.map_or(0, |parent| parent.stack);
                let rect = parent
                    .and_then(|p| p.rect.map(|_| (p.buffer_rect(), p.scale)))
                    .filter(|_| s.mapped)
                    .map(|(p, scale)| sub.placed(p, scale, (s.image_w, s.image_h)));
                if s.rect != rect || s.stack != stack {
                    if let Some(r) = s.rect {
                        self.dirty.add(r)
                    }

                    if let Some(r) = rect {
                        self.dirty.add(r)
                    }

                    if let Some(s) = self.surfaces.get_mut(i) {
                        s.rect = rect;
                        s.stack = stack;
                    }

                    changed = true;
                }
            }

            if !changed {
                break;
            }
        }
    }
}
