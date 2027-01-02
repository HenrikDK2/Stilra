use std::cell::RefCell;
use wayland_server::Resource;
use wayland_server::protocol::{wl_subsurface, wl_surface::WlSurface};
use wm_state::State;

thread_local! {
    static ORDER: RefCell<Vec<(isize, usize)>> = const { RefCell::new(Vec::new()) };
}

pub fn stage_place(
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
