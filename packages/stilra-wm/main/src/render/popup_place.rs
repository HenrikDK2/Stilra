//! Popup placement on screen: outline detection and arrange move popups as well as the
//! shell protocol does.
use crate::state::access::AccessState as _;
use crate::state::{Configure, State, Surface};
use wm_core::layout::Rect;

pub(crate) trait PopupPlaceState {
    fn position_popups(&mut self);

    /// The content area of `parent` and where `popup` sits on it, both on screen.
    fn popup_rect_on(&self, popup: &Surface, parent: &Surface) -> Option<(Rect, Rect)>;
}

impl PopupPlaceState for State {
    fn position_popups(&mut self) {
        if self.surfaces.iter().all(|s| s.popups.xdg.is_none()) {
            return;
        }

        self.invalidate_hit_cache();

        let locked = self.session.lock.locked();
        let mut parents = std::mem::take(&mut self.scratch.arrange.parents);
        let mut popups = std::mem::take(&mut self.scratch.arrange.popups);
        parents.rebuild(&self.surfaces);
        parents.popups_after_parents(&self.surfaces, &mut popups);

        for &index in &popups {
            let popup = &self.surfaces[index];
            let placed = parents
                .parent(popup)
                .filter(|_| !locked)
                .and_then(|parent| self.popup_rect_on(popup, &self.surfaces[parent]));

            if let Some((parent, rect)) = placed {
                self.configure_waiting_popup(index, parent, rect);
            }

            self.place_popup(index, placed.map(|(_, rect)| rect));
        }

        self.scratch.arrange.parents = parents;
        self.scratch.arrange.popups = popups;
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

trait PopupPlaceLocal {
    /// A popup whose initial commit arrived while locked (parent had no rect)
    /// receives its first configure once unlocked and its parent is placed.
    fn configure_waiting_popup(&mut self, index: usize, parent: Rect, rect: Rect);

    /// Moves popup `index` to `placed`, its content area; `None` takes it off the screen.
    fn place_popup(&mut self, index: usize, placed: Option<Rect>);
}

impl PopupPlaceLocal for State {
    fn configure_waiting_popup(&mut self, index: usize, parent: Rect, rect: Rect) {
        let surface = &mut self.surfaces[index];

        if surface.mapped || surface.configures.sent.is_some() {
            return;
        }

        let Some(popup) = surface.popups.xdg.as_mut().filter(|p| p.pending_configure) else {
            return;
        };

        let (local_x, local_y, w, h) = surface.scale.rect_to_logical((
            rect.x.saturating_sub(parent.x),
            rect.y.saturating_sub(parent.y),
            rect.w,
            rect.h,
        ));
        self.serial = self.serial.wrapping_add(1);

        if let Some(xdg) = &surface.xdg {
            popup.role.configure(local_x, local_y, w, h);
            xdg.configure(self.serial);
            popup.pending_configure = false;
            surface.configures.sent = Some(Configure {
                w: rect.w,
                h: rect.h,
                active: false,
                fullscreen: false,
            });
        }
    }

    fn place_popup(&mut self, index: usize, placed: Option<Rect>) {
        let surface = &mut self.surfaces[index];
        let border = surface.decoration.corners.rounded();
        let rect = placed.filter(|_| surface.mapped).map(|placed| {
            if border {
                let size = surface.geometry_rect();
                Rect::new(placed.x, placed.y, size.w, size.h).inset_by(-surface.border_width())
            } else {
                placed
            }
        });

        if surface.rect == rect && surface.decoration.border == border {
            return;
        }

        for area in [surface.rect, rect].into_iter().flatten() {
            self.dirty.add(area);
        }

        surface.rect = rect;
        surface.decoration.border = border;
    }
}
